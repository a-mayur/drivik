use std::collections::HashSet;
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use futures_util::Stream;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use uuid::Uuid;

use crate::crypto::{CHUNK, FileKey, SEALED_CHUNK, TAG, chunk_count};

/// The files that database rows refer to.
pub struct Known {
    pub blobs: HashSet<Uuid>,
    pub thumbs: HashSet<Uuid>,
    pub uploads: HashSet<Uuid>,
}

#[derive(Clone)]
pub struct Storage {
    root: PathBuf,
    blobs: PathBuf,
    thumbs: PathBuf,
    uploads: PathBuf,
    tmp: PathBuf,
}

impl Storage {
    pub fn prepare(data_dir: &Path) -> Result<Self, String> {
        let storage = Self {
            root: data_dir.to_path_buf(),
            blobs: data_dir.join("blobs"),
            thumbs: data_dir.join("thumbs"),
            uploads: data_dir.join("uploads"),
            tmp: data_dir.join("tmp"),
        };
        for dir in [&storage.blobs, &storage.thumbs, &storage.uploads] {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
        // Plaintext only lives here while a shrink job or a preview runs, so anything left over is wiped.
        if storage.tmp.exists() {
            std::fs::remove_dir_all(&storage.tmp)
                .map_err(|e| format!("cannot wipe {}: {e}", storage.tmp.display()))?;
        }
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&storage.tmp)
            .map_err(|e| format!("cannot create {}: {e}", storage.tmp.display()))?;
        let probe = storage.uploads.join(".write-test");
        std::fs::write(&probe, b"ok")
            .map_err(|e| format!("{} is not writable: {e}", storage.uploads.display()))?;
        std::fs::remove_file(&probe)
            .map_err(|e| format!("cannot remove {}: {e}", probe.display()))?;
        Ok(storage)
    }

    pub fn blob_path(&self, id: Uuid) -> PathBuf {
        sharded(&self.blobs, id)
    }

    pub fn thumb_path(&self, id: Uuid) -> PathBuf {
        sharded(&self.thumbs, id)
    }

    pub fn upload_path(&self, id: Uuid) -> PathBuf {
        self.uploads.join(id.simple().to_string())
    }

    /// A private working folder for one job, on the same disk as the blobs.
    pub fn job_dir(&self, id: Uuid) -> std::io::Result<PathBuf> {
        let dir = self.tmp.join(id.simple().to_string());
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        Ok(dir)
    }

    /// Moves a sealed file into place as the blob `id`.
    pub fn add_blob(&self, sealed: &Path, id: Uuid) -> std::io::Result<()> {
        move_into_place(sealed, &self.blob_path(id))
    }

    /// Moves a sealed file into place as the thumbnail or preview `id`.
    pub fn add_thumb(&self, sealed: &Path, id: Uuid) -> std::io::Result<()> {
        move_into_place(sealed, &self.thumb_path(id))
    }

    pub fn has_blobs(&self) -> bool {
        let mut files = Vec::new();
        collect_files(&self.blobs, &mut files);
        !files.is_empty()
    }

    pub fn free_space(&self) -> std::io::Result<u64> {
        fs4::available_space(&self.root)
    }

    pub fn total_space(&self) -> std::io::Result<u64> {
        fs4::total_space(&self.root)
    }

    pub async fn commit_upload(&self, id: Uuid) -> std::io::Result<()> {
        let target = self.blob_path(id);
        tokio::fs::create_dir_all(target.parent().expect("blob path has a parent")).await?;
        let source = self.upload_path(id);
        let file = tokio::fs::OpenOptions::new()
            .write(true)
            .open(&source)
            .await?
            .into_std()
            .await;
        tokio::task::spawn_blocking(move || file.set_modified(SystemTime::now()))
            .await
            .map_err(std::io::Error::other)??;
        tokio::fs::rename(source, target).await
    }

    pub async fn remove_blob(&self, id: Uuid) {
        remove_logged(&self.blob_path(id)).await;
    }

    pub async fn remove_thumb(&self, id: Uuid) {
        remove_logged(&self.thumb_path(id)).await;
    }

    pub async fn remove_upload(&self, id: Uuid) {
        remove_logged(&self.upload_path(id)).await;
    }

    /// Deletes blob, thumbnail and upload files that no database row refers to and that are older than `min_age`.
    pub fn sweep_orphans(&self, known: &Known, min_age: Duration) -> usize {
        let mut removed = 0;
        let (mut files, mut thumbs) = (Vec::new(), Vec::new());
        collect_files(&self.blobs, &mut files);
        collect_files(&self.thumbs, &mut thumbs);
        let uploads: Vec<PathBuf> = std::fs::read_dir(&self.uploads)
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        let now = SystemTime::now();
        for (path, known) in files
            .iter()
            .map(|p| (p, &known.blobs))
            .chain(thumbs.iter().map(|p| (p, &known.thumbs)))
            .chain(uploads.iter().map(|p| (p, &known.uploads)))
        {
            let referenced = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| Uuid::parse_str(n).ok())
                .is_some_and(|id| known.contains(&id));
            let old = std::fs::metadata(path)
                .and_then(|m| m.modified())
                .is_ok_and(|t| now.duration_since(t).unwrap_or_default() >= min_age);
            if !referenced && old {
                match std::fs::remove_file(path) {
                    Ok(()) => removed += 1,
                    Err(e) => tracing::error!("cannot delete orphan {}: {e}", path.display()),
                }
            }
        }
        removed
    }
}

fn sharded(dir: &Path, id: Uuid) -> PathBuf {
    let s = id.simple().to_string();
    dir.join(&s[0..2]).join(&s[2..4]).join(s)
}

fn move_into_place(sealed: &Path, target: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(target.parent().expect("a sharded path has a parent"))?;
    std::fs::rename(sealed, target)
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out);
        } else {
            out.push(path);
        }
    }
}

async fn remove_logged(path: &Path) {
    match tokio::fs::remove_file(path).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            tracing::error!("cannot delete {}: {e}", path.display())
        }
        _ => {}
    }
}

/// Creates a file only the server's user can read, for plaintext.
pub fn private_file(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

/// Encrypts the file at `plain` into `sealed`, chunk by chunk. Returns the plaintext size.
pub fn seal_file(plain: &Path, sealed: &Path, key: &FileKey) -> std::io::Result<u64> {
    let size = std::fs::metadata(plain)?.len();
    let last_index = chunk_count(size) - 1;
    let mut input = std::fs::File::open(plain)?;
    let mut output = std::io::BufWriter::new(private_file(sealed)?);
    let mut buf = vec![0u8; CHUNK];
    for index in 0..=last_index {
        let len = (size - index * CHUNK as u64).min(CHUNK as u64) as usize;
        input.read_exact(&mut buf[..len])?;
        output.write_all(&key.seal(index, index == last_index, &buf[..len]))?;
    }
    output
        .into_inner()
        .map_err(|e| e.into_error())?
        .sync_all()?;
    Ok(size)
}

/// Streams the plaintext bytes `start..=end` of an encrypted blob of `size` bytes.
pub fn decrypt_range(
    path: PathBuf,
    key: Arc<FileKey>,
    size: u64,
    start: u64,
    end: u64,
) -> impl Stream<Item = std::io::Result<Bytes>> {
    struct State {
        path: PathBuf,
        file: Option<tokio::fs::File>,
        key: Arc<FileKey>,
        size: u64,
        index: u64,
        last_index: u64,
        start: u64,
        end: u64,
    }
    let state = State {
        path,
        file: None,
        key,
        size,
        index: start / CHUNK as u64,
        last_index: chunk_count(size) - 1,
        start,
        end,
    };
    futures_util::stream::try_unfold(state, |mut s| async move {
        let chunk_start = s.index * CHUNK as u64;
        if s.size == 0 || chunk_start > s.end {
            return Ok(None);
        }
        if s.file.is_none() {
            let mut f = tokio::fs::File::open(&s.path).await?;
            f.seek(std::io::SeekFrom::Start(s.index * SEALED_CHUNK as u64))
                .await?;
            s.file = Some(f);
        }
        let plain_len = (s.size - chunk_start).min(CHUNK as u64) as usize;
        let mut sealed = vec![0u8; plain_len + TAG];
        s.file
            .as_mut()
            .expect("file opened")
            .read_exact(&mut sealed)
            .await?;
        let plain = s
            .key
            .open(s.index, s.index == s.last_index, &sealed)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let from = s.start.saturating_sub(chunk_start) as usize;
        let to = ((s.end - chunk_start) as usize + 1).min(plain.len());
        s.index += 1;
        Ok(Some((Bytes::copy_from_slice(&plain[from..to]), s)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::MasterKey;
    use futures_util::TryStreamExt;

    #[test]
    fn has_blobs_sees_nested_files() {
        let dir = std::env::temp_dir().join(format!("drivik-blobs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Storage::prepare(&dir).unwrap();
        assert!(!storage.has_blobs());
        let path = storage.blob_path(Uuid::new_v4());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"x").unwrap();
        assert!(storage.has_blobs());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_sweep_keeps_known_and_recent_files() {
        let dir = std::env::temp_dir().join(format!("drivik-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Storage::prepare(&dir).unwrap();
        let ids: Vec<Uuid> = (0..6).map(|_| Uuid::new_v4()).collect();
        let [blob, thumb, upload, old_blob, old_thumb, old_upload] = ids[..] else {
            unreachable!()
        };
        let keep = [
            storage.blob_path(blob),
            storage.thumb_path(thumb),
            storage.upload_path(upload),
        ];
        // A thumbnail's id is no reason to keep a blob, and so on.
        let gone = [
            storage.blob_path(old_blob),
            storage.blob_path(thumb),
            storage.thumb_path(old_thumb),
            storage.thumb_path(upload),
            storage.upload_path(old_upload),
            storage.upload_path(blob),
        ];
        for path in keep.iter().chain(&gone) {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"x").unwrap();
        }
        let known = Known {
            blobs: HashSet::from([blob]),
            thumbs: HashSet::from([thumb]),
            uploads: HashSet::from([upload]),
        };
        assert_eq!(storage.sweep_orphans(&known, Duration::from_secs(3600)), 0);
        assert_eq!(storage.sweep_orphans(&known, Duration::ZERO), gone.len());
        assert!(keep.iter().all(|p| p.exists()) && !gone.iter().any(|p| p.exists()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn sealed_files_decrypt() {
        let dir = std::env::temp_dir().join(format!("drivik-seal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let master = MasterKey::load_or_create(&dir.join("k")).unwrap();
        for len in [0, 10, CHUNK, CHUNK + 10] {
            let data: Vec<u8> = (0..len).map(|i| (i % 249) as u8).collect();
            let (plain, sealed) = (dir.join(format!("p{len}")), dir.join(format!("s{len}")));
            std::fs::write(&plain, &data).unwrap();
            let id = Uuid::new_v4();
            let (key, _, _) = master.new_file_key(id);
            assert_eq!(seal_file(&plain, &sealed, &key).unwrap(), len as u64);
            let parts: Vec<Bytes> = decrypt_range(
                sealed,
                Arc::new(key),
                len as u64,
                0,
                (len as u64).saturating_sub(1),
            )
            .try_collect()
            .await
            .unwrap();
            assert_eq!(parts.concat(), data);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn range_reads_cross_chunks() {
        let dir = std::env::temp_dir().join(format!("drivik-storage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let master = MasterKey::load_or_create(&dir.join("k")).unwrap();
        let id = Uuid::new_v4();
        let (key, _, _) = master.new_file_key(id);
        let data: Vec<u8> = (0..(CHUNK * 2 + 100)).map(|i| (i % 251) as u8).collect();
        let n = chunk_count(data.len() as u64);
        let mut sealed = Vec::new();
        for (i, part) in data.chunks(CHUNK).enumerate() {
            sealed.extend(key.seal(i as u64, i as u64 == n - 1, part));
        }
        let path = dir.join("blob");
        std::fs::write(&path, sealed).unwrap();
        let key = Arc::new(key);
        for (a, b) in [
            (0, data.len() as u64 - 1),
            (CHUNK as u64 - 5, CHUNK as u64 + 5),
            (CHUNK as u64 * 2, CHUNK as u64 * 2 + 99),
            (7, 7),
        ] {
            let parts: Vec<Bytes> =
                decrypt_range(path.clone(), key.clone(), data.len() as u64, a, b)
                    .try_collect()
                    .await
                    .unwrap();
            let got = parts.concat();
            assert_eq!(got, data[a as usize..=b as usize]);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
