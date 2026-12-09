use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use futures_util::Stream;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use uuid::Uuid;

use crate::crypto::{CHUNK, FileKey, SEALED_CHUNK, TAG, chunk_count};

#[derive(Clone)]
pub struct Storage {
    root: PathBuf,
    blobs: PathBuf,
    uploads: PathBuf,
}

impl Storage {
    pub fn prepare(data_dir: &Path) -> Result<Self, String> {
        let storage = Self {
            root: data_dir.to_path_buf(),
            blobs: data_dir.join("blobs"),
            uploads: data_dir.join("uploads"),
        };
        for dir in [&storage.blobs, &storage.uploads] {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
        let probe = storage.uploads.join(".write-test");
        std::fs::write(&probe, b"ok")
            .map_err(|e| format!("{} is not writable: {e}", storage.uploads.display()))?;
        std::fs::remove_file(&probe)
            .map_err(|e| format!("cannot remove {}: {e}", probe.display()))?;
        Ok(storage)
    }

    pub fn blob_path(&self, id: Uuid) -> PathBuf {
        let s = id.simple().to_string();
        self.blobs.join(&s[0..2]).join(&s[2..4]).join(s)
    }

    pub fn upload_path(&self, id: Uuid) -> PathBuf {
        self.uploads.join(id.simple().to_string())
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

    pub async fn remove_upload(&self, id: Uuid) {
        remove_logged(&self.upload_path(id)).await;
    }

    /// Deletes blob and upload files that no database row refers to and that are older than `min_age`.
    pub fn sweep_orphans(
        &self,
        known_blobs: &HashSet<Uuid>,
        known_uploads: &HashSet<Uuid>,
        min_age: Duration,
    ) -> usize {
        let mut removed = 0;
        let mut files = Vec::new();
        collect_files(&self.blobs, &mut files);
        let uploads: Vec<PathBuf> = std::fs::read_dir(&self.uploads)
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        let now = SystemTime::now();
        for (path, known) in files
            .iter()
            .map(|p| (p, known_blobs))
            .chain(uploads.iter().map(|p| (p, known_uploads)))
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
    }
}
