use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// Resolves FreeDesktop icon theme files for MIME types and standard folders with caching.
#[derive(Default)]
pub struct IconResolver {
    cache: Mutex<HashMap<String, Option<PathBuf>>>,
}

impl IconResolver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn resolve_icon_for_mime(&self, mime_type: &str, is_dir: bool) -> Option<PathBuf> {
        let key = if is_dir {
            "inode/directory".to_string()
        } else {
            mime_type.to_string()
        };

        if let Ok(guard) = self.cache.lock()
            && let Some(cached) = guard.get(&key)
        {
            return cached.clone();
        }

        let candidates: Vec<String> = if is_dir {
            vec!["folder".to_string(), "inode-directory".to_string()]
        } else {
            let dashed = mime_type.replace('/', "-");
            let generic = mime_type
                .split('/')
                .next()
                .map(|major| format!("{major}-x-generic"))
                .unwrap_or_else(|| "text-x-generic".to_string());
            vec![dashed, generic, "application-octet-stream".to_string()]
        };

        let found = candidates.into_iter().find_map(|name| {
            freedesktop_icons::lookup(&name)
                .with_size(48)
                .with_cache()
                .find()
        });

        if let Ok(mut guard) = self.cache.lock() {
            guard.insert(key, found.clone());
        }
        found
    }
}
