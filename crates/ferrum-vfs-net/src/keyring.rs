use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug, Clone)]
pub struct NetworkCredentials {
    pub username: String,
    pub password: Option<String>,
    pub key_path: Option<String>,
}

/// Secure credential store backed by Linux Secret Service (`oo7`) with an in-memory session cache.
#[derive(Default)]
pub struct CredentialStore {
    memory: Mutex<HashMap<String, NetworkCredentials>>,
}

impl CredentialStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Cache credentials in memory and attempt to persist them into the system Keyring (`oo7`).
    pub async fn store(&self, key: &str, creds: NetworkCredentials) {
        if let Ok(mut guard) = self.memory.lock() {
            guard.insert(key.to_string(), creds.clone());
        }

        if let Some(ref password) = creds.password
            && let Ok(keyring) = oo7::Keyring::new().await
        {
            let attrs = HashMap::from([
                ("application", "ferrum-files"),
                ("authority", key),
                ("username", creds.username.as_str()),
            ]);
            let _ = keyring
                .create_item(
                    &format!("Ferrum Files ({key})"),
                    &attrs,
                    password.as_bytes(),
                    true,
                )
                .await;
        }
    }

    /// Look up credentials from memory first, then query the system Secret Service keyring.
    pub async fn lookup(&self, key: &str) -> Option<NetworkCredentials> {
        if let Ok(guard) = self.memory.lock()
            && let Some(found) = guard.get(key)
        {
            return Some(found.clone());
        }

        let keyring = oo7::Keyring::new().await.ok()?;
        let attrs = HashMap::from([("application", "ferrum-files"), ("authority", key)]);
        let items = keyring.search_items(&attrs).await.ok()?;
        let item = items.into_iter().next()?;
        let item_attrs = item.attributes().await.ok()?;
        let username = item_attrs.get("username").cloned().unwrap_or_default();
        let secret = item.secret().await.ok()?;
        let password = String::from_utf8(secret.as_bytes().to_vec()).ok();

        let creds = NetworkCredentials {
            username,
            password,
            key_path: None,
        };
        if let Ok(mut guard) = self.memory.lock() {
            guard.insert(key.to_string(), creds.clone());
        }
        Some(creds)
    }
}
