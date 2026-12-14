use crate::message::Message;
use crate::state::FerrumApp;
use ferrum_config::{ConfigWatcher, config_dir_path};
use ferrum_jobs::JobManager;
use ferrum_vfs_local::DirWatcher;
use futures::SinkExt;
use iced::{Point, Subscription};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

/// Latest window-space cursor position updated lock-free from `listen_with` without emitting
/// a Message / triggering a full `view()` rebuild on every mouse move pixel!
static LAST_CURSOR_BITS: AtomicU64 = AtomicU64::new(0);

/// Enabled strictly while a file drag-and-drop operation is in progress so we get live
/// cursor coordinates, drop release, and window-exit detection with 0% idle overhead.
static FILE_DRAG_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn set_file_drag_active(active: bool) {
    FILE_DRAG_ACTIVE.store(active, Ordering::Relaxed);
}

fn store_cursor_pos(pos: Point) {
    let bits = ((pos.x.to_bits() as u64) << 32) | (pos.y.to_bits() as u64);
    LAST_CURSOR_BITS.store(bits, Ordering::Relaxed);
}

pub fn last_cursor_pos() -> Point {
    let bits = LAST_CURSOR_BITS.load(Ordering::Relaxed);
    if bits == 0 {
        return Point::new(260.0, 140.0);
    }
    let x = f32::from_bits((bits >> 32) as u32);
    let y = f32::from_bits(bits as u32);
    Point::new(x, y)
}

#[derive(Clone)]
struct JobSubData {
    manager: Arc<JobManager>,
}

impl Hash for JobSubData {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.manager).hash(state);
    }
}

fn job_events_stream(data: &JobSubData) -> impl futures::Stream<Item = Message> + Send + use<> {
    let manager = data.manager.clone();
    iced::stream::channel(64, async move |mut sender| {
        let mut rx = manager.subscribe();
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if sender.send(Message::JobEventReceived(ev)).await.is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    })
}

#[allow(clippy::ptr_arg)]
fn dir_watch_stream(paths: &Vec<PathBuf>) -> impl futures::Stream<Item = Message> + Send + use<> {
    let watched = paths.clone();
    iced::stream::channel(32, async move |mut sender| {
        let Ok((mut watcher, mut rx)) = DirWatcher::new(Duration::from_millis(220)) else {
            futures::future::pending::<()>().await;
            return;
        };
        for p in &watched {
            let _ = watcher.watch(p);
        }
        while let Some(ev) = rx.recv().await {
            if sender
                .send(Message::ExternalWatchTriggered(ev.directory))
                .await
                .is_err()
            {
                break;
            }
        }
    })
}

#[allow(clippy::ptr_arg)]
fn config_watch_stream(dir: &PathBuf) -> impl futures::Stream<Item = Message> + Send + use<> {
    let dir = dir.clone();
    iced::stream::channel(8, async move |mut sender| {
        let Some((_watcher, mut rx)) = ConfigWatcher::start(&dir) else {
            futures::future::pending::<()>().await;
            return;
        };
        while rx.recv().await.is_some() {
            if sender.send(Message::ReloadConfig).await.is_err() {
                break;
            }
        }
    })
}

fn dbus_service_stream(_marker: &u8) -> impl futures::Stream<Item = Message> + Send + use<> {
    iced::stream::channel(
        16,
        async move |mut sender| match ferrum_sys::start_file_manager1_service().await {
            Ok((_conn, mut rx)) => {
                while let Some(cmd) = rx.recv().await {
                    if sender.send(Message::DbusCommand(cmd)).await.is_err() {
                        break;
                    }
                }
            }
            Err(err) => {
                tracing::debug!(%err, "FileManager1 D-Bus service unavailable or already owned");
                futures::future::pending::<()>().await;
            }
        },
    )
}

pub fn subscription(app: &FerrumApp) -> Subscription<Message> {
    let mut subs = Vec::new();

    // 1. Keyboard shortcuts, window resize/focus/external-drop, lock-free cursor tracking,
    // and on-demand global drag tracking (strictly gated on `FILE_DRAG_ACTIVE`).
    // IMPORTANT: Never match `Window::RedrawRequested` or emit idle `CursorMoved` messages!
    subs.push(iced::event::listen_with(|ev, status, _id| match &ev {
        iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
            store_cursor_pos(*position);
            if FILE_DRAG_ACTIVE.load(Ordering::Relaxed) {
                Some(Message::FileDragMoved(*position))
            } else {
                None
            }
        }
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
            if FILE_DRAG_ACTIVE.load(Ordering::Relaxed) {
                Some(Message::FinishFileDrag)
            } else {
                None
            }
        }
        iced::Event::Mouse(iced::mouse::Event::CursorLeft) => {
            if FILE_DRAG_ACTIVE.load(Ordering::Relaxed) {
                Some(Message::FileDragLeftWindow)
            } else {
                None
            }
        }
        iced::Event::Keyboard(
            iced::keyboard::Event::KeyPressed { .. }
            | iced::keyboard::Event::KeyReleased { .. }
            | iced::keyboard::Event::ModifiersChanged(_),
        )
        | iced::Event::Window(
            iced::window::Event::Resized(_)
            | iced::window::Event::Focused
            | iced::window::Event::Unfocused
            | iced::window::Event::FileHovered(_)
            | iced::window::Event::FileDropped(_)
            | iced::window::Event::FilesHoveredLeft,
        ) => Some(Message::IcedEvent(ev, status)),
        _ => None,
    }));

    // 2. JobManager progress & conflict broadcast stream.
    subs.push(Subscription::run_with(
        JobSubData {
            manager: app.job_manager.clone(),
        },
        job_events_stream,
    ));

    // 3. Real-time directory watcher for visible local tabs.
    let mut watched_dirs = Vec::new();
    if let Some(p) = app.left_pane.tab().current_uri().to_local_path() {
        watched_dirs.push(p);
    }
    if let Some(ref right) = app.right_pane
        && let Some(p) = right.tab().current_uri().to_local_path()
        && !watched_dirs.contains(&p)
    {
        watched_dirs.push(p);
    }
    if !watched_dirs.is_empty() {
        subs.push(Subscription::run_with(watched_dirs, dir_watch_stream));
    }

    // 4. Config / theme hot-reload watcher.
    subs.push(Subscription::run_with(
        config_dir_path(),
        config_watch_stream,
    ));

    // 5. D-Bus org.freedesktop.FileManager1 integration.
    subs.push(Subscription::run_with(1u8, dbus_service_stream));

    // 6. Periodic UDisks2 device poll (every 8s) for hotplug resilience.
    subs.push(iced::time::every(Duration::from_secs(8)).map(|_| Message::RefreshDevices));

    // 7. Keep embedded terminal subscription alive while PTY exists (prevents iced_term drop panic on hide).
    if let Some(ref term) = app.terminal {
        subs.push(term.subscription().map(Message::TerminalEvent));
    }

    Subscription::batch(subs)
}
