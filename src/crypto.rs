use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand::RngCore;
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub const CHUNK: usize = 1 << 20;
pub const TAG: usize = 16;
pub const SEALED_CHUNK: usize = CHUNK + TAG;
const KEY_CHECK_PLAIN: &[u8] = b"drivik-key-check-v1";

pub struct MasterKey(XChaCha20Poly1305);

impl MasterKey {
    pub fn load_or_create(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            let mut key = [0u8; 32];
            rand::rngs::OsRng.fill_bytes(&mut key);
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(path)
                .map_err(|e| format!("cannot create {}: {e}", path.display()))?;
            file.write_all(&key)
                .and_then(|_| file.sync_all())
                .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
            tracing::warn!(
                "created a new master key at {}. Back it up: without it no file can be read.",
                path.display()
            );
        }
        let bytes =
            std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let key: [u8; 32] = bytes.as_slice().try_into().map_err(|_| {
            format!(
                "{} must be exactly 32 bytes, found {}",
                path.display(),
                bytes.len()
            )
        })?;
        if std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o077 != 0) {
            tracing::warn!(
                "{} is readable by other users; run chmod 600 on it",
                path.display()
            );
        }
        Ok(Self(XChaCha20Poly1305::new(&key.into())))
    }

    pub fn wrap(&self, plain: &[u8]) -> Vec<u8> {
        let mut nonce = [0u8; 24];
        rand::rngs::OsRng.fill_bytes(&mut nonce);
        let mut out = nonce.to_vec();
        out.extend(
            self.0
                .encrypt(XNonce::from_slice(&nonce), plain)
                .expect("encryption cannot fail"),
        );
        out
    }

    pub fn unwrap(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        if sealed.len() < 24 + TAG {
            return Err("sealed value too short".into());
        }
        let (nonce, ct) = sealed.split_at(24);
        self.0
            .decrypt(XNonce::from_slice(nonce), ct)
            .map_err(|_| "wrong master key or damaged value".into())
    }

    pub fn key_check(&self) -> Vec<u8> {
        self.wrap(KEY_CHECK_PLAIN)
    }

    pub fn verify_key_check(&self, sealed: &[u8]) -> bool {
        self.unwrap(sealed).is_ok_and(|p| p == KEY_CHECK_PLAIN)
    }

    pub fn new_file_key(&self, blob_id: Uuid) -> (FileKey, Vec<u8>, Vec<u8>) {
        let mut dek = [0u8; 32];
        let mut prefix = [0u8; 16];
        rand::rngs::OsRng.fill_bytes(&mut dek);
        rand::rngs::OsRng.fill_bytes(&mut prefix);
        let wrapped = self.wrap(&dek);
        (
            FileKey::new(&dek, prefix, blob_id),
            wrapped,
            prefix.to_vec(),
        )
    }

    pub fn open_file_key(
        &self,
        blob_id: Uuid,
        wrapped: &[u8],
        prefix: &[u8],
    ) -> Result<FileKey, String> {
        let dek: [u8; 32] = self
            .unwrap(wrapped)?
            .as_slice()
            .try_into()
            .map_err(|_| "bad data key length".to_string())?;
        let prefix: [u8; 16] = prefix
            .try_into()
            .map_err(|_| "bad nonce prefix length".to_string())?;
        Ok(FileKey::new(&dek, prefix, blob_id))
    }
}

pub struct FileKey {
    cipher: XChaCha20Poly1305,
    prefix: [u8; 16],
    blob_id: Uuid,
}

impl FileKey {
    fn new(dek: &[u8; 32], prefix: [u8; 16], blob_id: Uuid) -> Self {
        Self {
            cipher: XChaCha20Poly1305::new(dek.into()),
            prefix,
            blob_id,
        }
    }

    fn nonce_and_aad(&self, index: u64, last: bool) -> ([u8; 24], [u8; 25]) {
        let mut nonce = [0u8; 24];
        nonce[..16].copy_from_slice(&self.prefix);
        nonce[16..].copy_from_slice(&index.to_be_bytes());
        let mut aad = [0u8; 25];
        aad[..16].copy_from_slice(self.blob_id.as_bytes());
        aad[16..24].copy_from_slice(&index.to_be_bytes());
        aad[24] = u8::from(last);
        (nonce, aad)
    }

    pub fn seal(&self, index: u64, last: bool, plain: &[u8]) -> Vec<u8> {
        let (nonce, aad) = self.nonce_and_aad(index, last);
        self.cipher
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: plain,
                    aad: &aad,
                },
            )
            .expect("encryption cannot fail")
    }

    pub fn open(&self, index: u64, last: bool, sealed: &[u8]) -> Result<Vec<u8>, String> {
        let (nonce, aad) = self.nonce_and_aad(index, last);
        self.cipher
            .decrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: sealed,
                    aad: &aad,
                },
            )
            .map_err(|_| {
                format!(
                    "chunk {index} of blob {} failed authentication",
                    self.blob_id
                )
            })
    }
}

pub fn chunk_count(size: u64) -> u64 {
    size.div_ceil(CHUNK as u64).max(1)
}

pub fn sealed_size(size: u64) -> u64 {
    size + chunk_count(size) * TAG as u64
}

pub fn random_token() -> String {
    use base64::Engine;
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// `length` random characters, each picked evenly from `alphabet`.
pub fn random_chars(alphabet: &[u8], length: usize) -> String {
    use rand::Rng;
    let mut rng = rand::rngs::OsRng;
    (0..length)
        .map(|_| alphabet[rng.gen_range(0..alphabet.len())] as char)
        .collect()
}

pub fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn master() -> MasterKey {
        MasterKey(XChaCha20Poly1305::new(&[7u8; 32].into()))
    }

    #[test]
    fn chunks_round_trip_and_reject_tampering() {
        let m = master();
        let id = Uuid::new_v4();
        let (key, wrapped, prefix) = m.new_file_key(id);
        let sealed = key.seal(3, true, b"hello");
        let reopened = m.open_file_key(id, &wrapped, &prefix).unwrap();
        assert_eq!(reopened.open(3, true, &sealed).unwrap(), b"hello");
        assert!(reopened.open(2, true, &sealed).is_err(), "reordered chunk");
        assert!(reopened.open(3, false, &sealed).is_err(), "truncation flag");
        assert!(
            m.open_file_key(Uuid::new_v4(), &wrapped, &prefix)
                .unwrap()
                .open(3, true, &sealed)
                .is_err(),
            "other blob"
        );
    }

    #[test]
    fn key_check_detects_other_key() {
        let check = master().key_check();
        assert!(master().verify_key_check(&check));
        assert!(!MasterKey(XChaCha20Poly1305::new(&[8u8; 32].into())).verify_key_check(&check));
    }

    #[test]
    fn sizes() {
        assert_eq!(chunk_count(0), 1);
        assert_eq!(chunk_count(CHUNK as u64), 1);
        assert_eq!(chunk_count(CHUNK as u64 + 1), 2);
        assert_eq!(sealed_size(10), 10 + TAG as u64);
    }
}
