use crate::types::{
    ConflictAction, ConflictDecision, ConflictInfo, JobEvent, JobId, JobProgress, JobRequest,
    JobSnapshot, JobStatus,
};
use crate::undo::UndoAction;
use ferrum_core::{FerrumError, Result, Scheme, VfsRouter, VfsUri};
use ferrum_vfs_archive::{
    ArchiveProgress, compress_to_tar_zst_with_progress, compress_to_zip_with_progress,
    extract_archive_with_progress,
};
use ferrum_vfs_local::LocalVfs;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{Mutex, broadcast, oneshot, watch};
use tokio_util::sync::CancellationToken;

struct JobControl {
    cancel: CancellationToken,
    pause_tx: watch::Sender<bool>,
    conflict_tx: Option<oneshot::Sender<ConflictDecision>>,
}

/// Asynchronous background job runner supporting cross-VFS transfers, pause/cancel,
/// conflict resolution, and progress broadcasting.
pub struct JobManager {
    router: Arc<VfsRouter>,
    next_id: AtomicU64,
    events_tx: broadcast::Sender<JobEvent>,
    controls: Arc<Mutex<HashMap<JobId, JobControl>>>,
}

impl JobManager {
    pub fn new(router: Arc<VfsRouter>) -> Self {
        let (events_tx, _) = broadcast::channel(256);
        Self {
            router,
            next_id: AtomicU64::new(1),
            events_tx,
            controls: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<JobEvent> {
        self.events_tx.subscribe()
    }

    pub async fn submit(&self, request: JobRequest) -> JobId {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let cancel = CancellationToken::new();
        let (pause_tx, pause_rx) = watch::channel(false);

        {
            let mut map = self.controls.lock().await;
            map.insert(
                id,
                JobControl {
                    cancel: cancel.clone(),
                    pause_tx,
                    conflict_tx: None,
                },
            );
        }

        let title = request.title();
        let pausable = request.is_pausable();
        let _ = self.events_tx.send(JobEvent::Updated(JobSnapshot {
            id,
            title: title.clone(),
            status: JobStatus::Queued,
            progress: JobProgress::default(),
            pausable,
        }));

        let router = self.router.clone();
        let events_tx = self.events_tx.clone();
        let controls = self.controls.clone();

        tokio::spawn(async move {
            let mut ctx = ExecCtx {
                id,
                title: title.clone(),
                pausable,
                router,
                events_tx: events_tx.clone(),
                controls: controls.clone(),
                cancel,
                pause_rx,
                progress: JobProgress::default(),
                default_conflict: None,
                started_at: Instant::now(),
            };

            ctx.emit_status(JobStatus::Running);
            match ctx.execute(request).await {
                Ok(undo) => {
                    ctx.emit_status(JobStatus::Completed);
                    let _ = events_tx.send(JobEvent::Completed { id, undo });
                }
                Err(FerrumError::Cancelled) => {
                    ctx.emit_status(JobStatus::Cancelled);
                }
                Err(err) => {
                    let msg = err.to_string();
                    ctx.emit_status(JobStatus::Failed(msg.clone()));
                    let _ = events_tx.send(JobEvent::Failed { id, error: msg });
                }
            }

            controls.lock().await.remove(&id);
        });

        id
    }

    pub async fn cancel(&self, id: JobId) {
        let mut map = self.controls.lock().await;
        if let Some(ctrl) = map.get_mut(&id) {
            ctrl.cancel.cancel();
            if let Some(tx) = ctrl.conflict_tx.take() {
                let _ = tx.send(ConflictDecision {
                    action: ConflictAction::Cancel,
                    apply_to_all: false,
                });
            }
        }
    }

    pub async fn set_paused(&self, id: JobId, paused: bool) {
        let map = self.controls.lock().await;
        if let Some(ctrl) = map.get(&id) {
            let _ = ctrl.pause_tx.send(paused);
        }
    }

    pub async fn resolve_conflict(&self, id: JobId, decision: ConflictDecision) {
        let mut map = self.controls.lock().await;
        if let Some(ctrl) = map.get_mut(&id)
            && let Some(tx) = ctrl.conflict_tx.take()
        {
            let _ = tx.send(decision);
        }
    }
}

struct ExecCtx {
    id: JobId,
    title: String,
    pausable: bool,
    router: Arc<VfsRouter>,
    events_tx: broadcast::Sender<JobEvent>,
    controls: Arc<Mutex<HashMap<JobId, JobControl>>>,
    cancel: CancellationToken,
    pause_rx: watch::Receiver<bool>,
    progress: JobProgress,
    default_conflict: Option<ConflictAction>,
    started_at: Instant,
}

impl ExecCtx {
    fn emit_status(&self, status: JobStatus) {
        let _ = self.events_tx.send(JobEvent::Updated(JobSnapshot {
            id: self.id,
            title: self.title.clone(),
            status,
            progress: self.progress.clone(),
            pausable: self.pausable,
        }));
    }

    async fn check_pause_and_cancel(&mut self) -> Result<()> {
        if self.cancel.is_cancelled() {
            return Err(FerrumError::Cancelled);
        }
        if *self.pause_rx.borrow() {
            self.emit_status(JobStatus::Paused);
            while *self.pause_rx.borrow() {
                tokio::select! {
                    _ = self.cancel.cancelled() => return Err(FerrumError::Cancelled),
                    res = self.pause_rx.changed() => {
                        if res.is_err() {
                            break;
                        }
                    }
                }
            }
            self.emit_status(JobStatus::Running);
        }
        Ok(())
    }

    async fn ask_conflict(&mut self, source: &VfsUri, dest: &VfsUri) -> Result<ConflictAction> {
        if let Some(action) = self.default_conflict {
            return Ok(action);
        }

        let source_size = self.router.stat(source).await.map_or(0, |e| e.size);
        let dest_size = self.router.stat(dest).await.map_or(0, |e| e.size);
        let info = ConflictInfo {
            job_id: self.id,
            source: source.clone(),
            destination: dest.clone(),
            source_size,
            dest_size,
        };

        let (tx, rx) = oneshot::channel();
        {
            let mut map = self.controls.lock().await;
            if let Some(ctrl) = map.get_mut(&self.id) {
                ctrl.conflict_tx = Some(tx);
            }
        }

        self.emit_status(JobStatus::WaitingConflict(info.clone()));
        let _ = self.events_tx.send(JobEvent::Conflict(info));

        let decision = tokio::select! {
            _ = self.cancel.cancelled() => return Err(FerrumError::Cancelled),
            res = rx => res.unwrap_or(ConflictDecision {
                action: ConflictAction::Cancel,
                apply_to_all: false,
            }),
        };

        if decision.apply_to_all && decision.action != ConflictAction::Cancel {
            self.default_conflict = Some(decision.action);
        }
        self.emit_status(JobStatus::Running);
        Ok(decision.action)
    }

    async fn unique_name(&self, dest: &VfsUri) -> VfsUri {
        let Some(parent) = dest.parent() else {
            return dest.clone();
        };
        let orig = dest.file_name().unwrap_or("copia");
        let (stem, ext) = match orig.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s, Some(e)),
            _ => (orig, None),
        };
        for i in 1..10_000 {
            let candidate_name = match ext {
                Some(e) => format!("{stem} ({i}).{e}"),
                None => format!("{stem} ({i})"),
            };
            let candidate = parent.join(&candidate_name);
            if !self.router.exists(&candidate).await {
                return candidate;
            }
        }
        dest.clone()
    }

    async fn execute(&mut self, req: JobRequest) -> Result<Option<UndoAction>> {
        match req {
            JobRequest::CreateDir { uri } => {
                self.progress.items_total = 1;
                self.router.backend_for(&uri)?.create_dir(&uri).await?;
                self.progress.items_done = 1;
                Ok(Some(UndoAction::Created { uris: vec![uri] }))
            }
            JobRequest::CreateFile { uri } => {
                self.progress.items_total = 1;
                let mut w = self.router.backend_for(&uri)?.open_write(&uri).await?;
                w.flush().await?;
                self.progress.items_done = 1;
                Ok(Some(UndoAction::Created { uris: vec![uri] }))
            }
            JobRequest::Rename { from, to } => {
                self.progress.items_total = 1;
                let mut target = to;
                if self.router.exists(&target).await {
                    match self.ask_conflict(&from, &target).await? {
                        ConflictAction::Overwrite => {}
                        ConflictAction::Skip => return Ok(None),
                        ConflictAction::AutoRename => target = self.unique_name(&target).await,
                        ConflictAction::Cancel => return Err(FerrumError::Cancelled),
                    }
                }
                self.router
                    .backend_for(&from)?
                    .rename(&from, &target)
                    .await?;
                self.progress.items_done = 1;
                Ok(Some(UndoAction::Rename { from, to: target }))
            }
            JobRequest::Delete { targets } => {
                self.progress.items_total = targets.len();
                for target in targets {
                    self.check_pause_and_cancel().await?;
                    self.progress.current_item =
                        target.file_name().unwrap_or(target.path()).to_string();
                    self.emit_status(JobStatus::Running);
                    self.router
                        .backend_for(&target)?
                        .remove(&target, true)
                        .await?;
                    self.progress.items_done += 1;
                }
                Ok(None)
            }
            JobRequest::Trash { targets } => {
                self.progress.items_total = targets.len();
                let mut names = Vec::new();
                for target in targets {
                    self.check_pause_and_cancel().await?;
                    let name = target.file_name().unwrap_or(target.path()).to_string();
                    self.progress.current_item = name.clone();
                    self.emit_status(JobStatus::Running);
                    self.router.backend_for(&target)?.trash(&target).await?;
                    names.push(name);
                    self.progress.items_done += 1;
                }
                Ok(Some(UndoAction::Trash {
                    original_names: names,
                }))
            }
            JobRequest::Copy { sources, dest_dir } => {
                let mut created = Vec::new();
                self.progress.items_total = sources.len();
                for src in sources {
                    self.check_pause_and_cancel().await?;
                    let name = src.file_name().unwrap_or("item");
                    let mut dst = dest_dir.join(name);
                    if dst == src {
                        dst = self.unique_name(&dst).await;
                    } else if self.router.exists(&dst).await {
                        match self.ask_conflict(&src, &dst).await? {
                            ConflictAction::Overwrite => {}
                            ConflictAction::Skip => {
                                self.progress.items_done += 1;
                                continue;
                            }
                            ConflictAction::AutoRename => dst = self.unique_name(&dst).await,
                            ConflictAction::Cancel => return Err(FerrumError::Cancelled),
                        }
                    }
                    self.copy_recursive(&src, &dst).await?;
                    created.push(dst);
                    self.progress.items_done += 1;
                }
                Ok(if created.is_empty() {
                    None
                } else {
                    Some(UndoAction::Created { uris: created })
                })
            }
            JobRequest::Move { sources, dest_dir } => {
                let mut moved_pairs = Vec::new();
                self.progress.items_total = sources.len();
                for src in sources {
                    self.check_pause_and_cancel().await?;
                    let name = src.file_name().unwrap_or("item");
                    let mut dst = dest_dir.join(name);
                    if dst == src {
                        self.progress.items_done += 1;
                        continue;
                    }
                    if self.router.exists(&dst).await {
                        match self.ask_conflict(&src, &dst).await? {
                            ConflictAction::Overwrite => {}
                            ConflictAction::Skip => {
                                self.progress.items_done += 1;
                                continue;
                            }
                            ConflictAction::AutoRename => dst = self.unique_name(&dst).await,
                            ConflictAction::Cancel => return Err(FerrumError::Cancelled),
                        }
                    }

                    let fast_local_rename = src.scheme() == &Scheme::File
                        && dst.scheme() == &Scheme::File
                        && match (src.to_local_path(), dst.to_local_path()) {
                            (Some(s), Some(d)) => LocalVfs::same_device(&s, &d),
                            _ => false,
                        };

                    if fast_local_rename {
                        self.router.backend_for(&src)?.rename(&src, &dst).await?;
                    } else {
                        self.copy_recursive(&src, &dst).await?;
                        self.router.backend_for(&src)?.remove(&src, true).await?;
                    }
                    moved_pairs.push((src, dst));
                    self.progress.items_done += 1;
                }
                Ok(if moved_pairs.is_empty() {
                    None
                } else {
                    Some(UndoAction::Move { pairs: moved_pairs })
                })
            }
            JobRequest::CompressZip { sources, output } => {
                let id = self.id;
                let title = self.title.clone();
                let pausable = self.pausable;
                let events_tx = self.events_tx.clone();
                let started_at = self.started_at;
                let cancel = self.cancel.clone();
                let out_uri = VfsUri::from_local_path(&output);

                compress_to_zip_with_progress(sources, output, cancel, move |p| {
                    emit_archive_progress(id, &title, pausable, &events_tx, started_at, p);
                })
                .await?;
                self.progress.items_done = self.progress.items_total.max(1);
                self.progress.bytes_done = self.progress.bytes_total.max(1);
                self.progress.bytes_total = self.progress.bytes_total.max(1);
                Ok(Some(UndoAction::Created {
                    uris: vec![out_uri],
                }))
            }
            JobRequest::CompressTarZst { sources, output } => {
                let id = self.id;
                let title = self.title.clone();
                let pausable = self.pausable;
                let events_tx = self.events_tx.clone();
                let started_at = self.started_at;
                let cancel = self.cancel.clone();
                let out_uri = VfsUri::from_local_path(&output);

                compress_to_tar_zst_with_progress(sources, output, cancel, move |p| {
                    emit_archive_progress(id, &title, pausable, &events_tx, started_at, p);
                })
                .await?;
                self.progress.items_done = self.progress.items_total.max(1);
                self.progress.bytes_done = self.progress.bytes_total.max(1);
                self.progress.bytes_total = self.progress.bytes_total.max(1);
                Ok(Some(UndoAction::Created {
                    uris: vec![out_uri],
                }))
            }
            JobRequest::ExtractArchive { archive, dest_dir } => {
                let id = self.id;
                let title = self.title.clone();
                let pausable = self.pausable;
                let events_tx = self.events_tx.clone();
                let started_at = self.started_at;
                let cancel = self.cancel.clone();
                let dest_uri = VfsUri::from_local_path(&dest_dir);

                extract_archive_with_progress(archive, dest_dir, cancel, move |p| {
                    emit_archive_progress(id, &title, pausable, &events_tx, started_at, p);
                })
                .await?;
                self.progress.items_done = self.progress.items_total.max(1);
                self.progress.bytes_done = self.progress.bytes_total.max(1);
                self.progress.bytes_total = self.progress.bytes_total.max(1);
                Ok(Some(UndoAction::Created {
                    uris: vec![dest_uri],
                }))
            }
        }
    }

    fn copy_recursive<'a>(
        &'a mut self,
        src: &'a VfsUri,
        dst: &'a VfsUri,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + 'a>> {
        Box::pin(async move {
            self.check_pause_and_cancel().await?;
            let meta = self.router.stat(src).await?;
            self.progress.current_item = meta.name.clone();

            if meta.kind == ferrum_core::FileKind::Directory {
                self.router.backend_for(dst)?.create_dir(dst).await?;
                let children = self.router.list_dir_vec(src, self.cancel.clone()).await?;
                self.progress.items_total += children.len();
                for child in children {
                    let child_dst = dst.join(&child.name);
                    self.copy_recursive(&child.uri, &child_dst).await?;
                }
                Ok(())
            } else {
                self.progress.bytes_total += meta.size;
                let mut reader = self.router.backend_for(src)?.open_read(src).await?;
                let mut writer = self.router.backend_for(dst)?.open_write(dst).await?;
                let mut buf = vec![0u8; 64 * 1024];
                let mut last_emit = Instant::now();

                loop {
                    self.check_pause_and_cancel().await?;
                    let n = reader.read(&mut buf).await?;
                    if n == 0 {
                        break;
                    }
                    writer.write_all(&buf[..n]).await?;
                    self.progress.bytes_done += n as u64;

                    if last_emit.elapsed().as_millis() >= 80 {
                        let elapsed = self.started_at.elapsed().as_secs_f64().max(0.001);
                        self.progress.speed_bps =
                            (self.progress.bytes_done as f64 / elapsed) as u64;
                        self.emit_status(JobStatus::Running);
                        last_emit = Instant::now();
                    }
                }
                writer.flush().await?;
                self.emit_status(JobStatus::Running);
                Ok(())
            }
        })
    }
}

fn emit_archive_progress(
    id: JobId,
    title: &str,
    pausable: bool,
    events_tx: &broadcast::Sender<JobEvent>,
    started_at: Instant,
    p: ArchiveProgress,
) {
    let elapsed = started_at.elapsed().as_secs_f64().max(0.001);
    let speed_bps = (p.bytes_done as f64 / elapsed) as u64;
    let _ = events_tx.send(JobEvent::Updated(JobSnapshot {
        id,
        title: title.to_string(),
        status: JobStatus::Running,
        progress: JobProgress {
            items_done: p.items_done,
            items_total: p.items_total,
            bytes_done: p.bytes_done,
            bytes_total: p.bytes_total,
            current_item: p.current_item,
            speed_bps,
        },
        pausable,
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn copy_move_and_conflict_autorename() {
        let dir = tempdir().unwrap();
        let src_dir = dir.path().join("src");
        let dst_dir = dir.path().join("dst");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(&dst_dir).unwrap();
        std::fs::write(src_dir.join("note.txt"), b"hello world").unwrap();
        std::fs::write(dst_dir.join("note.txt"), b"existing").unwrap();

        let mut router = VfsRouter::new();
        router.register(Arc::new(LocalVfs::new()));
        let manager = Arc::new(JobManager::new(Arc::new(router)));
        let mut rx = manager.subscribe();

        let job_id = manager
            .submit(JobRequest::Copy {
                sources: vec![VfsUri::from_local_path(src_dir.join("note.txt"))],
                dest_dir: VfsUri::from_local_path(&dst_dir),
            })
            .await;

        let mut completed = false;
        while let Ok(ev) = rx.recv().await {
            match ev {
                JobEvent::Conflict(info) if info.job_id == job_id => {
                    manager
                        .resolve_conflict(
                            job_id,
                            ConflictDecision {
                                action: ConflictAction::AutoRename,
                                apply_to_all: false,
                            },
                        )
                        .await;
                }
                JobEvent::Completed { id, .. } if id == job_id => {
                    completed = true;
                    break;
                }
                JobEvent::Failed { id, error } if id == job_id => {
                    panic!("job failed unexpectedly: {error}");
                }
                _ => {}
            }
        }
        assert!(completed);
        assert!(dst_dir.join("note (1).txt").exists());
        assert_eq!(
            std::fs::read(dst_dir.join("note.txt")).unwrap(),
            b"existing"
        );
    }

    #[tokio::test]
    async fn compress_zip_job_reports_progress_and_completes() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("data.bin");
        std::fs::write(&src, vec![42u8; 128 * 1024]).unwrap();
        let out_zip = dir.path().join("data.zip");

        let mut router = VfsRouter::new();
        router.register(Arc::new(LocalVfs::new()));
        let manager = Arc::new(JobManager::new(Arc::new(router)));
        let mut rx = manager.subscribe();

        let job_id = manager
            .submit(JobRequest::CompressZip {
                sources: vec![src],
                output: out_zip.clone(),
            })
            .await;

        let mut saw_progress = false;
        let mut completed = false;
        while let Ok(ev) = rx.recv().await {
            match ev {
                JobEvent::Updated(snap) if snap.id == job_id => {
                    if snap.progress.bytes_total > 0 {
                        saw_progress = true;
                    }
                }
                JobEvent::Completed { id, .. } if id == job_id => {
                    completed = true;
                    break;
                }
                JobEvent::Failed { id, error } if id == job_id => {
                    panic!("compress job failed: {error}");
                }
                _ => {}
            }
        }
        assert!(saw_progress);
        assert!(completed);
        assert!(out_zip.exists());
    }
}
