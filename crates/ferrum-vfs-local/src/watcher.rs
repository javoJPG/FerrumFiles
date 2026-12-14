use ferrum_core::{FerrumError, Result};
use notify::event::{AccessKind, AccessMode, EventKind, ModifyKind};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher, recommended_watcher};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc as std_mpsc};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// Debounced change event emitted for watched directories.
#[derive(Debug, Clone)]
pub struct WatchEvent {
    pub directory: PathBuf,
    pub changed_paths: Vec<PathBuf>,
}

/// Only react to actual filesystem mutations.
///
/// Crucially, `notify`'s Linux inotify backend subscribes to `IN_OPEN`, which fires every
/// time `LocalVfs::list_dir`, `infer::get_from_path`, or `ThumbnailService` reads a file
/// or directory. Ignoring `Access(Open)` / `Access(Read)` prevents infinite reload loops!
fn is_mutating_event(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Create(_)
            | EventKind::Remove(_)
            | EventKind::Modify(
                ModifyKind::Data(_)
                    | ModifyKind::Name(_)
                    | ModifyKind::Metadata(_)
                    | ModifyKind::Any
            )
            | EventKind::Access(AccessKind::Close(AccessMode::Write))
    )
}

/// Real-time directory watcher backed by `notify` with mutation filtering and debouncing
/// to avoid read-triggered feedback loops and UI event storms.
pub struct DirWatcher {
    watcher: RecommendedWatcher,
    watched: Arc<Mutex<HashSet<PathBuf>>>,
    stop_tx: Option<std_mpsc::Sender<()>>,
}

impl Drop for DirWatcher {
    fn drop(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
    }
}

impl DirWatcher {
    pub fn new(debounce: Duration) -> Result<(Self, mpsc::Receiver<WatchEvent>)> {
        let (tx, rx) = mpsc::channel::<WatchEvent>(64);
        let (raw_tx, raw_rx) = std_mpsc::channel::<Vec<PathBuf>>();
        let (stop_tx, stop_rx) = std_mpsc::channel::<()>();
        let watched = Arc::new(Mutex::new(HashSet::<PathBuf>::new()));
        let watched_for_thread = watched.clone();

        let watcher = recommended_watcher(move |res: notify::Result<Event>| {
            if let Ok(event) = res
                && is_mutating_event(&event.kind)
                && !event.paths.is_empty()
            {
                let _ = raw_tx.send(event.paths);
            }
        })
        .map_err(|e| FerrumError::System(format!("watcher init failed: {e}")))?;

        std::thread::Builder::new()
            .name("ferrum-dir-debounce".to_string())
            .spawn(move || {
                let mut pending: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
                let mut deadline: Option<Instant> = None;

                loop {
                    if stop_rx.try_recv().is_ok() {
                        break;
                    }

                    let wait = deadline
                        .map(|d| d.saturating_duration_since(Instant::now()))
                        .unwrap_or(Duration::from_millis(200));

                    match raw_rx.recv_timeout(wait) {
                        Ok(paths) => {
                            let watched_guard = watched_for_thread.lock().ok();
                            for p in paths {
                                let dir = if watched_guard.as_ref().is_some_and(|w| w.contains(&p))
                                {
                                    p.clone()
                                } else {
                                    p.parent()
                                        .map(Path::to_path_buf)
                                        .unwrap_or_else(|| p.clone())
                                };
                                let list = pending.entry(dir).or_default();
                                if !list.contains(&p) {
                                    list.push(p);
                                }
                            }
                            if deadline.is_none() && !pending.is_empty() {
                                deadline = Some(Instant::now() + debounce);
                            }
                        }
                        Err(std_mpsc::RecvTimeoutError::Timeout) => {
                            if let Some(d) = deadline
                                && Instant::now() >= d
                            {
                                deadline = None;
                                for (directory, changed_paths) in pending.drain() {
                                    if tx
                                        .try_send(WatchEvent {
                                            directory,
                                            changed_paths,
                                        })
                                        .is_err()
                                    {
                                        // Channel closed or full; if closed exit cleanly.
                                        if tx.is_closed() {
                                            return;
                                        }
                                    }
                                }
                            }
                        }
                        Err(std_mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .map_err(|e| FerrumError::System(format!("watcher thread failed: {e}")))?;

        Ok((
            Self {
                watcher,
                watched,
                stop_tx: Some(stop_tx),
            },
            rx,
        ))
    }

    pub fn watch(&mut self, dir: &Path) -> Result<()> {
        let canonical = dir.to_path_buf();
        if self
            .watched
            .lock()
            .ok()
            .is_some_and(|w| w.contains(&canonical))
        {
            return Ok(());
        }
        self.watcher
            .watch(&canonical, RecursiveMode::NonRecursive)
            .map_err(|e| FerrumError::System(format!("watch {}: {e}", canonical.display())))?;
        if let Ok(mut w) = self.watched.lock() {
            w.insert(canonical);
        }
        Ok(())
    }

    pub fn unwatch(&mut self, dir: &Path) {
        let removed = self.watched.lock().ok().is_some_and(|mut w| w.remove(dir));
        if removed {
            let _ = self.watcher.unwatch(dir);
        }
    }

    pub fn sync_watched(&mut self, active_dirs: &HashSet<PathBuf>) {
        let to_remove: Vec<PathBuf> = self
            .watched
            .lock()
            .ok()
            .map(|w| {
                w.iter()
                    .filter(|d| !active_dirs.contains(*d))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        for d in to_remove {
            self.unwatch(&d);
        }
        for d in active_dirs {
            if let Err(err) = self.watch(d) {
                tracing::debug!(path = %d.display(), %err, "failed to watch directory");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn watcher_ignores_reads_and_detects_writes() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("existing.txt");
        std::fs::write(&file, b"hello").unwrap();

        let (mut watcher, mut rx) = DirWatcher::new(Duration::from_millis(80)).unwrap();
        watcher.watch(dir.path()).unwrap();

        // Reading directory and file must NOT trigger a watch event (prevents IN_OPEN loop).
        let _entries: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
        let _content = std::fs::read(&file).unwrap();

        let read_ev = tokio::time::timeout(Duration::from_millis(220), rx.recv()).await;
        assert!(
            read_ev.is_err(),
            "reading files must not emit WatchEvent, got: {read_ev:?}"
        );

        // Creating a new file MUST trigger a WatchEvent for the directory.
        std::fs::write(dir.path().join("new.txt"), b"world").unwrap();
        let write_ev = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("expected watch event on file create")
            .expect("watcher channel closed");
        assert_eq!(write_ev.directory, dir.path());
    }
}
