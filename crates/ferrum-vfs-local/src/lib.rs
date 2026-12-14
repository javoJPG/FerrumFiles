pub mod local;
pub mod trash_vfs;
pub mod watcher;

pub use local::LocalVfs;
pub use trash_vfs::{TrashItemInfo, TrashVfs};
pub use watcher::{DirWatcher, WatchEvent};
