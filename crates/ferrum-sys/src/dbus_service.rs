use ferrum_core::{FerrumError, Result, VfsUri};
use tokio::sync::mpsc;

/// Commands received via the FreeDesktop `org.freedesktop.FileManager1` D-Bus interface.
#[derive(Debug, Clone)]
pub enum FileManagerCommand {
    ShowFolders(Vec<VfsUri>),
    ShowItems(Vec<VfsUri>),
    ShowItemProperties(Vec<VfsUri>),
}

struct FileManager1 {
    tx: mpsc::Sender<FileManagerCommand>,
}

#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl FileManager1 {
    async fn show_folders(&self, uris: Vec<String>, _startup_id: &str) {
        let parsed: Vec<VfsUri> = uris.iter().filter_map(|u| VfsUri::parse(u).ok()).collect();
        let _ = self.tx.send(FileManagerCommand::ShowFolders(parsed)).await;
    }

    async fn show_items(&self, uris: Vec<String>, _startup_id: &str) {
        let parsed: Vec<VfsUri> = uris.iter().filter_map(|u| VfsUri::parse(u).ok()).collect();
        let _ = self.tx.send(FileManagerCommand::ShowItems(parsed)).await;
    }

    async fn show_item_properties(&self, uris: Vec<String>, _startup_id: &str) {
        let parsed: Vec<VfsUri> = uris.iter().filter_map(|u| VfsUri::parse(u).ok()).collect();
        let _ = self
            .tx
            .send(FileManagerCommand::ShowItemProperties(parsed))
            .await;
    }
}

/// Register the `org.freedesktop.FileManager1` D-Bus service on the user session bus.
pub async fn start_file_manager1_service()
-> Result<(zbus::Connection, mpsc::Receiver<FileManagerCommand>)> {
    let (tx, rx) = mpsc::channel(32);
    let conn = zbus::connection::Builder::session()
        .map_err(|e| FerrumError::System(format!("session dbus builder error: {e}")))?
        .name("org.freedesktop.FileManager1")
        .map_err(|e| FerrumError::System(format!("dbus name error: {e}")))?
        .serve_at("/org/freedesktop/FileManager1", FileManager1 { tx })
        .map_err(|e| FerrumError::System(format!("dbus serve_at error: {e}")))?
        .build()
        .await
        .map_err(|e| FerrumError::System(format!("dbus build error: {e}")))?;

    tracing::info!("registered org.freedesktop.FileManager1 on session bus");
    Ok((conn, rx))
}
