use ferrum_core::{FerrumError, Result, VfsUri};
use std::collections::HashMap;
use std::path::PathBuf;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

/// Represents a mounted or mountable Linux storage volume (internal disk, USB, SD card).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageDevice {
    pub object_path: String,
    pub drive_object_path: Option<String>,
    pub device_node: String,
    pub label: String,
    pub fs_type: String,
    pub size_bytes: u64,
    pub mount_point: Option<PathBuf>,
    pub removable: bool,
    pub ejectable: bool,
}

impl StorageDevice {
    pub fn display_name(&self) -> String {
        if !self.label.is_empty() {
            self.label.clone()
        } else if let Some(mp) = &self.mount_point {
            mp.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| mp.to_string_lossy().to_string())
        } else {
            self.device_node.clone()
        }
    }

    pub fn mount_uri(&self) -> Option<VfsUri> {
        self.mount_point.as_ref().map(VfsUri::from_local_path)
    }
}

type ManagedObjects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;

/// Query UDisks2 via system D-Bus for storage volumes, falling back to `/proc/mounts` if unavailable.
pub async fn list_storage_devices() -> Vec<StorageDevice> {
    match list_via_udisks2().await {
        Ok(devs) if !devs.is_empty() => devs,
        Ok(_) | Err(_) => list_via_proc_mounts(),
    }
}

async fn list_via_udisks2() -> Result<Vec<StorageDevice>> {
    let conn = zbus::Connection::system()
        .await
        .map_err(|e| FerrumError::System(format!("system dbus connect failed: {e}")))?;

    let proxy = zbus::Proxy::new(
        &conn,
        "org.freedesktop.UDisks2",
        "/org/freedesktop/UDisks2",
        "org.freedesktop.DBus.ObjectManager",
    )
    .await
    .map_err(|e| FerrumError::System(format!("udisks2 proxy error: {e}")))?;

    let objects: ManagedObjects = proxy
        .call("GetManagedObjects", &())
        .await
        .map_err(|e| FerrumError::System(format!("udisks2 GetManagedObjects failed: {e}")))?;

    // Collect drive properties (removable / ejectable / model).
    let mut drives: HashMap<String, (bool, bool, String)> = HashMap::new();
    for (obj_path, ifaces) in &objects {
        if let Some(drive) = ifaces.get("org.freedesktop.UDisks2.Drive") {
            let removable = get_bool(drive, "Removable").unwrap_or(false);
            let ejectable = get_bool(drive, "Ejectable").unwrap_or(false);
            let model = get_string(drive, "Model").unwrap_or_default();
            drives.insert(obj_path.to_string(), (removable, ejectable, model));
        }
    }

    let mut devices = Vec::new();
    for (obj_path, ifaces) in &objects {
        let Some(fs) = ifaces.get("org.freedesktop.UDisks2.Filesystem") else {
            continue;
        };
        let Some(block) = ifaces.get("org.freedesktop.UDisks2.Block") else {
            continue;
        };
        if get_bool(block, "HintIgnore").unwrap_or(false) {
            continue;
        }

        let device_node = get_byte_string(block, "Device").unwrap_or_default();
        if device_node.starts_with("/dev/loop") {
            continue;
        }

        let label = get_string(block, "IdLabel").unwrap_or_default();
        let fs_type = get_string(block, "IdType").unwrap_or_default();
        let size_bytes = get_u64(block, "Size").unwrap_or(0);
        let drive_path = get_object_path(block, "Drive");
        let (removable, ejectable, model) = drive_path
            .as_ref()
            .and_then(|dp| drives.get(dp))
            .cloned()
            .unwrap_or((false, false, String::new()));

        let mount_point = get_mount_points(fs).into_iter().next();

        let effective_label = if !label.is_empty() {
            label
        } else if !model.is_empty() {
            model
        } else {
            String::new()
        };

        devices.push(StorageDevice {
            object_path: obj_path.to_string(),
            drive_object_path: drive_path.filter(|p| p != "/"),
            device_node,
            label: effective_label,
            fs_type,
            size_bytes,
            mount_point,
            removable,
            ejectable,
        });
    }

    devices.sort_by(|a, b| {
        b.removable
            .cmp(&a.removable)
            .then_with(|| a.display_name().cmp(&b.display_name()))
    });

    Ok(devices)
}

/// Mount an unmounted UDisks2 block filesystem and return the resulting mount path.
pub async fn mount_device(object_path: &str) -> Result<PathBuf> {
    let conn = zbus::Connection::system()
        .await
        .map_err(|e| FerrumError::System(format!("system dbus connect failed: {e}")))?;
    let proxy = zbus::Proxy::new(
        &conn,
        "org.freedesktop.UDisks2",
        object_path,
        "org.freedesktop.UDisks2.Filesystem",
    )
    .await
    .map_err(|e| FerrumError::System(format!("udisks2 filesystem proxy error: {e}")))?;

    let opts: HashMap<&str, Value<'_>> = HashMap::new();
    let mount_path: String = proxy
        .call("Mount", &(opts,))
        .await
        .map_err(|e| FerrumError::System(format!("No se pudo montar el dispositivo: {e}")))?;
    Ok(PathBuf::from(mount_path))
}

/// Unmount a mounted UDisks2 block filesystem cleanly.
pub async fn unmount_device(object_path: &str) -> Result<()> {
    let conn = zbus::Connection::system()
        .await
        .map_err(|e| FerrumError::System(format!("system dbus connect failed: {e}")))?;
    let proxy = zbus::Proxy::new(
        &conn,
        "org.freedesktop.UDisks2",
        object_path,
        "org.freedesktop.UDisks2.Filesystem",
    )
    .await
    .map_err(|e| FerrumError::System(format!("udisks2 filesystem proxy error: {e}")))?;

    let opts: HashMap<&str, Value<'_>> = HashMap::new();
    let _: () = proxy
        .call("Unmount", &(opts,))
        .await
        .map_err(|e| FerrumError::System(format!("No se pudo desmontar (¿en uso?): {e}")))?;
    Ok(())
}

/// Safely eject a removable drive via UDisks2.
pub async fn eject_device(device: &StorageDevice) -> Result<()> {
    if device.mount_point.is_some() {
        unmount_device(&device.object_path).await?;
    }
    let Some(drive_path) = &device.drive_object_path else {
        return Ok(());
    };
    let conn = zbus::Connection::system()
        .await
        .map_err(|e| FerrumError::System(format!("system dbus connect failed: {e}")))?;
    let proxy = zbus::Proxy::new(
        &conn,
        "org.freedesktop.UDisks2",
        drive_path.as_str(),
        "org.freedesktop.UDisks2.Drive",
    )
    .await
    .map_err(|e| FerrumError::System(format!("udisks2 drive proxy error: {e}")))?;

    let opts: HashMap<&str, Value<'_>> = HashMap::new();
    let _: () = proxy
        .call("Eject", &(opts,))
        .await
        .map_err(|e| FerrumError::System(format!("No se pudo expulsar la unidad: {e}")))?;
    Ok(())
}

fn list_via_proc_mounts() -> Vec<StorageDevice> {
    let Ok(content) = std::fs::read_to_string("/proc/mounts") else {
        return Vec::new();
    };
    let mut devices = Vec::new();
    for line in content.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 3 {
            continue;
        }
        let dev = parts[0];
        let mp = parts[1].replace("\\040", " ");
        let fs = parts[2];
        if !dev.starts_with("/dev/") || dev.starts_with("/dev/loop") {
            continue;
        }
        let removable = mp.starts_with("/run/media/") || mp.starts_with("/media/");
        let label = if mp == "/" {
            "Sistema (/)".to_string()
        } else {
            PathBuf::from(&mp)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| mp.clone())
        };
        devices.push(StorageDevice {
            object_path: String::new(),
            drive_object_path: None,
            device_node: dev.to_string(),
            label,
            fs_type: fs.to_string(),
            size_bytes: 0,
            mount_point: Some(PathBuf::from(mp)),
            removable,
            ejectable: removable,
        });
    }
    devices
}

fn get_string(props: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    props
        .get(key)
        .and_then(|v| String::try_from(v.clone()).ok())
}

fn get_bool(props: &HashMap<String, OwnedValue>, key: &str) -> Option<bool> {
    props.get(key).and_then(|v| bool::try_from(v.clone()).ok())
}

fn get_u64(props: &HashMap<String, OwnedValue>, key: &str) -> Option<u64> {
    props.get(key).and_then(|v| u64::try_from(v.clone()).ok())
}

fn get_object_path(props: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    props
        .get(key)
        .and_then(|v| OwnedObjectPath::try_from(v.clone()).ok())
        .map(|p| p.to_string())
}

fn get_byte_string(props: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    let bytes: Vec<u8> = props.get(key)?.clone().try_into().ok()?;
    let trimmed = bytes.split(|&b| b == 0).next().unwrap_or(&bytes);
    Some(String::from_utf8_lossy(trimmed).to_string())
}

fn get_mount_points(props: &HashMap<String, OwnedValue>) -> Vec<PathBuf> {
    let Some(val) = props.get("MountPoints") else {
        return Vec::new();
    };
    let Ok(list) = Vec::<Vec<u8>>::try_from(val.clone()) else {
        return Vec::new();
    };
    list.into_iter()
        .map(|bytes| {
            let trimmed = bytes.split(|&b| b == 0).next().unwrap_or(&bytes);
            PathBuf::from(String::from_utf8_lossy(trimmed).to_string())
        })
        .collect()
}
