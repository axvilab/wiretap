//! Where payloads wait between the ingest ports and DuckDB: memory first, then the spool on disk.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use laravel::config::Section;
use laravel::container::singleton;
use serde::Serialize;

use super::{Format, Item};
use crate::config::Wiretap;

/// Payloads held in memory at most, in bytes; past it they wait in the spool.
pub const MEMORY_LIMIT: usize = 64 * 1024 * 1024;

/// The payloads waiting to be written, and what happened to payloads so far.
pub struct Buffer {
    memory: Mutex<Memory>,
    pub spool: Spool,
    accepted: AtomicU64,
    spooled: AtomicU64,
    written: AtomicU64,
    rejected: AtomicU64,
    dropped: AtomicU64,
}

#[derive(Default)]
struct Memory {
    items: VecDeque<Item>,
    bytes: usize,
}

/// What `GET /api/status` shows.
#[derive(Debug, Serialize)]
pub struct Snapshot {
    /// Payloads taken in since the server started.
    pub accepted: u64,
    /// Of those, payloads that waited on disk because memory was full.
    pub spooled: u64,
    /// Payloads written to DuckDB.
    pub written: u64,
    /// Payloads moved to `rejected/`.
    pub rejected: u64,
    /// Payloads lost because the disk was full.
    pub dropped: u64,
    /// Bytes waiting in memory now.
    pub buffered_bytes: usize,
}

#[singleton]
async fn buffer_service(config: Section<Wiretap>) -> laravel::Result<Buffer> {
    let base = &laravel::config().app.base_path;
    Ok(Buffer::new(Spool::new(base.join(&config.spool_path))))
}

/// The application's buffer.
pub async fn buffer() -> laravel::Result<std::sync::Arc<Buffer>> {
    Ok(laravel::resolve::<Buffer>().await?.into())
}

impl Buffer {
    pub fn new(spool: Spool) -> Self {
        Self {
            memory: Mutex::new(Memory::default()),
            spool,
            accepted: AtomicU64::new(0),
            spooled: AtomicU64::new(0),
            written: AtomicU64::new(0),
            rejected: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
        }
    }

    /// Takes a payload in: into memory while it fits, else onto disk. Never waits for DuckDB.
    pub async fn accept(&self, item: Item) {
        self.accepted.fetch_add(1, Ordering::Relaxed);
        let Some(item) = self.push_memory(item) else {
            return;
        };

        match self.spool.write(&item).await {
            Ok(_) => {
                self.spooled.fetch_add(1, Ordering::Relaxed);
            }
            Err(error) => {
                let dropped = self.dropped.fetch_add(1, Ordering::Relaxed) + 1;
                tracing::error!(dropped, %error, "Wiretap dropped a payload: memory is full and the spool can't be written");
            }
        }
    }

    /// Puts the item in memory, or hands it back when memory is full.
    fn push_memory(&self, item: Item) -> Option<Item> {
        let mut memory = self.memory.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if memory.bytes + item.body.len() > MEMORY_LIMIT {
            return Some(item);
        }
        memory.bytes += item.body.len();
        memory.items.push_back(item);
        None
    }

    /// Takes payloads from memory, oldest first, until about `bytes` of them.
    pub fn take_memory(&self, bytes: usize) -> Vec<Item> {
        let mut memory = self.memory.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut taken = Vec::new();
        let mut size = 0;
        while size < bytes
            && let Some(item) = memory.items.pop_front()
        {
            size += item.body.len();
            taken.push(item);
        }
        memory.bytes -= size;
        taken
    }

    /// Moves everything in memory to the spool, as the server stops.
    pub async fn spool_memory(&self) {
        for item in self.take_memory(usize::MAX) {
            if let Err(error) = self.spool.write(&item).await {
                let dropped = self.dropped.fetch_add(1, Ordering::Relaxed) + 1;
                tracing::error!(dropped, %error, "Wiretap dropped a payload: the spool can't be written");
            }
        }
    }

    pub fn written(&self, payloads: usize) {
        self.written.fetch_add(payloads as u64, Ordering::Relaxed);
    }

    pub fn rejected(&self) {
        self.rejected.fetch_add(1, Ordering::Relaxed);
    }

    pub fn dropped(&self) {
        let dropped = self.dropped.fetch_add(1, Ordering::Relaxed) + 1;
        tracing::error!(dropped, "Wiretap dropped a payload");
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            accepted: self.accepted.load(Ordering::Relaxed),
            spooled: self.spooled.load(Ordering::Relaxed),
            written: self.written.load(Ordering::Relaxed),
            rejected: self.rejected.load(Ordering::Relaxed),
            dropped: self.dropped.load(Ordering::Relaxed),
            buffered_bytes: self
                .memory
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .bytes,
        }
    }
}

/// The directory where payloads wait on disk, one file each, named so they sort oldest first.
#[derive(Clone, Debug)]
pub struct Spool {
    dir: PathBuf,
}

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

impl Spool {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn rejected_dir(&self) -> PathBuf {
        self.dir.join("rejected")
    }

    /// Writes the payload to a file of its own: to a hidden name first, then renamed, so the
    /// drain never reads half a file.
    pub async fn write(&self, item: &Item) -> std::io::Result<PathBuf> {
        tokio::fs::create_dir_all(&self.dir).await?;
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let name = format!("{nanos:020}-{sequence:010}.{}", item.format.extension());
        let hidden = self.dir.join(format!(".{name}"));
        let path = self.dir.join(&name);

        if let Err(error) = tokio::fs::write(&hidden, &item.body).await {
            let _ = tokio::fs::remove_file(&hidden).await;
            return Err(error);
        }
        tokio::fs::rename(&hidden, &path).await?;
        Ok(path)
    }

    /// The oldest waiting files, at most `limit`.
    pub async fn oldest(&self, limit: usize) -> std::io::Result<Vec<PathBuf>> {
        let mut entries = match tokio::fs::read_dir(&self.dir).await {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut names = Vec::new();
        while let Some(entry) = entries.next_entry().await? {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with('.') && Format::from_file_name(&name).is_some() && entry.file_type().await?.is_file() {
                names.push(name);
            }
        }
        names.sort_unstable();
        names.truncate(limit);
        Ok(names.into_iter().map(|name| self.dir.join(name)).collect())
    }

    pub async fn read(&self, path: &Path) -> std::io::Result<Item> {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let format = Format::from_file_name(&name).ok_or_else(|| std::io::Error::other("not a spool file"))?;
        Ok(Item {
            format,
            body: tokio::fs::read(path).await?,
        })
    }

    pub async fn remove(&self, path: &Path) -> std::io::Result<()> {
        tokio::fs::remove_file(path).await
    }

    /// Keeps a payload that can't be stored in `rejected/`, with `<name>.reason` beside it.
    /// `from` is its spool file, when it waited in the spool.
    pub async fn reject(&self, item: &Item, from: Option<&Path>, reason: &str) -> std::io::Result<()> {
        let dir = self.rejected_dir();
        tokio::fs::create_dir_all(&dir).await?;
        let path = match from {
            Some(from) => {
                let to = dir.join(from.file_name().unwrap_or_default());
                tokio::fs::rename(from, &to).await?;
                to
            }
            None => Self { dir: dir.clone() }.write(item).await?,
        };
        let mut reason_path = path.into_os_string();
        reason_path.push(".reason");
        tokio::fs::write(reason_path, format!("{reason}\n")).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(body: &str) -> Item {
        Item {
            format: Format::Wiretap,
            body: body.as_bytes().to_vec(),
        }
    }

    #[tokio::test]
    async fn memory_first_then_the_spool() {
        let dir = tempfile::tempdir().unwrap();
        let buffer = Buffer::new(Spool::new(dir.path()));

        buffer.accept(item("{}")).await;
        buffer
            .accept(Item {
                format: Format::OtlpProtobuf,
                body: vec![0; MEMORY_LIMIT],
            })
            .await;

        let snapshot = buffer.snapshot();
        assert_eq!(
            (snapshot.accepted, snapshot.spooled, snapshot.buffered_bytes),
            (2, 1, 2)
        );
        let files = buffer.spool.oldest(10).await.unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(buffer.spool.read(&files[0]).await.unwrap().format, Format::OtlpProtobuf);
        assert_eq!(buffer.take_memory(1).len(), 1);
        assert_eq!(buffer.snapshot().buffered_bytes, 0);
    }

    #[tokio::test]
    async fn the_spool_gives_files_oldest_first_and_keeps_rejected_apart() {
        let dir = tempfile::tempdir().unwrap();
        let spool = Spool::new(dir.path());
        let first = spool.write(&item("1")).await.unwrap();
        let second = spool.write(&item("2")).await.unwrap();

        assert_eq!(spool.oldest(10).await.unwrap(), [first.clone(), second.clone()]);

        spool.reject(&item("1"), Some(&first), "invalid JSON").await.unwrap();
        spool.reject(&item("3"), None, "unknown version").await.unwrap();

        assert_eq!(spool.oldest(10).await.unwrap(), [second]);
        let rejected = std::fs::read_dir(dir.path().join("rejected")).unwrap().count();
        assert_eq!(rejected, 4);
    }

    #[tokio::test]
    async fn spooling_memory_on_stop_keeps_everything() {
        let dir = tempfile::tempdir().unwrap();
        let buffer = Buffer::new(Spool::new(dir.path()));
        buffer.accept(item("a")).await;
        buffer.accept(item("b")).await;

        buffer.spool_memory().await;

        assert_eq!(buffer.spool.oldest(10).await.unwrap().len(), 2);
        assert_eq!(buffer.snapshot().buffered_bytes, 0);
    }

    #[tokio::test]
    async fn an_unwritable_spool_counts_as_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("not-a-dir");
        std::fs::write(&file, "").unwrap();
        let buffer = Buffer::new(Spool::new(&file));

        buffer
            .accept(Item {
                format: Format::Wiretap,
                body: vec![0; MEMORY_LIMIT + 1],
            })
            .await;

        assert_eq!(buffer.snapshot().dropped, 1);
    }
}
