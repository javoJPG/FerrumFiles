use ferrum_core::{VfsRouter, VfsUri};
use ferrum_jobs::{JobEvent, JobManager, JobRequest};
use ferrum_vfs_archive::{ArchiveVfs, compress_to_zip};
use ferrum_vfs_local::LocalVfs;
use std::sync::Arc;

#[tokio::test]
async fn cross_vfs_copy_from_archive_to_local_filesystem() {
    let tmp = std::env::temp_dir().join(format!("ferrum-cross-vfs-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("source_data");
    let out_dir = tmp.join("dest_local");
    std::fs::create_dir_all(&src_dir).expect("create src dir");
    std::fs::create_dir_all(&out_dir).expect("create out dir");
    std::fs::write(src_dir.join("hello.txt"), b"cross-vfs payload").expect("write sample");

    let zip_path = tmp.join("pack.zip");
    compress_to_zip(vec![src_dir], zip_path.clone())
        .await
        .expect("compress zip");

    let mut router = VfsRouter::new();
    router.register(Arc::new(LocalVfs::new()));
    router.register(Arc::new(ArchiveVfs::default()));
    let manager = JobManager::new(Arc::new(router));
    let mut rx = manager.subscribe();

    // Copy directly from `archive://.../pack.zip!/source_data/hello.txt` to local folder!
    let archive_file_uri = VfsUri::from_archive(&zip_path, "source_data/hello.txt");
    let job_id = manager
        .submit(JobRequest::Copy {
            sources: vec![archive_file_uri],
            dest_dir: VfsUri::from_local_path(&out_dir),
        })
        .await;

    let mut ok = false;
    while let Ok(ev) = rx.recv().await {
        match ev {
            JobEvent::Completed { id, .. } if id == job_id => {
                ok = true;
                break;
            }
            JobEvent::Failed { id, error } if id == job_id => {
                panic!("cross-vfs copy failed: {error}");
            }
            _ => {}
        }
    }

    assert!(ok);
    let copied = std::fs::read(out_dir.join("hello.txt")).expect("read copied file");
    assert_eq!(copied, b"cross-vfs payload");
    let _ = std::fs::remove_dir_all(&tmp);
}
