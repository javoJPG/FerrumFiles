use notify::event::{AccessKind, AccessMode, EventKind, ModifyKind};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher, recommended_watcher};
use std::path::Path;
use std::sync::mpsc as std_mpsc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// Only reload config when files are actually created, modified, renamed, or deleted.
/// Ignoring `Access(Open)` / `Access(Read)` prevents infinite reload loops when reading `config.toml`!
fn is_config_mutation(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Create(_)
            | EventKind::Remove(_)
            | EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Name(_) | ModifyKind::Any)
            | EventKind::Access(AccessKind::Close(AccessMode::Write))
    )
}

/// Watches `~/.config/ferrum` for live hot-reload of `config.toml`, `actions.toml`, and themes.
pub struct ConfigWatcher {
    _watcher: RecommendedWatcher,
    stop_tx: Option<std_mpsc::Sender<()>>,
}

impl Drop for ConfigWatcher {
    fn drop(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
    }
}

impl ConfigWatcher {
    pub fn start(config_dir: &Path) -> Option<(Self, mpsc::Receiver<()>)> {
        if !config_dir.exists() {
            let _ = std::fs::create_dir_all(config_dir);
        }
        let (tx, rx) = mpsc::channel::<()>(8);
        let (raw_tx, raw_rx) = std_mpsc::channel::<()>();
        let (stop_tx, stop_rx) = std_mpsc::channel::<()>();

        let mut watcher = recommended_watcher(move |res: notify::Result<Event>| {
            if let Ok(event) = res
                && is_config_mutation(&event.kind)
                && !event.paths.is_empty()
            {
                let _ = raw_tx.send(());
            }
        })
        .ok()?;

        watcher.watch(config_dir, RecursiveMode::Recursive).ok()?;

        let debounce = Duration::from_millis(250);
        std::thread::Builder::new()
            .name("ferrum-cfg-debounce".to_string())
            .spawn(move || {
                let mut deadline: Option<Instant> = None;
                loop {
                    if stop_rx.try_recv().is_ok() {
                        break;
                    }
                    let wait = deadline
                        .map(|d| d.saturating_duration_since(Instant::now()))
                        .unwrap_or(Duration::from_millis(250));
                    match raw_rx.recv_timeout(wait) {
                        Ok(()) => {
                            if deadline.is_none() {
                                deadline = Some(Instant::now() + debounce);
                            }
                        }
                        Err(std_mpsc::RecvTimeoutError::Timeout) => {
                            if let Some(d) = deadline
                                && Instant::now() >= d
                            {
                                deadline = None;
                                if tx.try_send(()).is_err() && tx.is_closed() {
                                    break;
                                }
                            }
                        }
                        Err(std_mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .ok()?;

        Some((
            Self {
                _watcher: watcher,
                stop_tx: Some(stop_tx),
            },
            rx,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn config_watcher_ignores_reads_and_triggers_on_writes() {
        let dir = tempdir().unwrap();
        let cfg = dir.path().join("config.toml");
        std::fs::write(&cfg, "bookmarks = []\n").unwrap();

        let (_watcher, mut rx) = ConfigWatcher::start(dir.path()).unwrap();

        // Reading config.toml must NOT trigger ReloadConfig (prevents IN_OPEN loop).
        let _ = std::fs::read_to_string(&cfg).unwrap();
        let read_ev = tokio::time::timeout(Duration::from_millis(350), rx.recv()).await;
        assert!(read_ev.is_err(), "reading config must not trigger reload");

        // Writing config.toml MUST trigger ReloadConfig.
        std::fs::write(&cfg, "bookmarks = [\"/tmp\"]\n").unwrap();
        let write_ev = tokio::time::timeout(Duration::from_secs(2), rx.recv()).await;
        assert!(write_ev.is_ok(), "writing config must trigger reload");
    }
}
