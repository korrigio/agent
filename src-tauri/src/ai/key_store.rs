//! The key store of the system, the only place where secrets are kept: the credential manager on Windows, the keychain
//! on macOS, and the secret service (KWallet, GNOME Keyring) on Linux.

use std::sync::Arc;

use keyring::{Entry, Error};

use super::Problem;
use super::http::log;

pub trait KeyStore: Send + Sync + 'static {
    /// Nothing means that there is no such entry.
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, Problem>;
    fn write(&self, name: &str, secret: &[u8]) -> Result<(), Problem>;
    /// Also succeeds if there is no such entry.
    fn delete(&self, name: &str) -> Result<(), Problem>;
}

/// The entries of one app.
pub struct SystemKeyStore {
    pub app: String,
}

fn refused(error: Error) -> Problem {
    // Some of these errors carry the content of the entry, so only their text is logged.
    log(&format!("the key store refused: {error}"), &[]);
    Problem::KeyStore
}

impl KeyStore for SystemKeyStore {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, Problem> {
        match Entry::new(&self.app, name).and_then(|entry| entry.get_secret()) {
            Ok(secret) => Ok(Some(secret)),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(refused(error)),
        }
    }

    fn write(&self, name: &str, secret: &[u8]) -> Result<(), Problem> {
        let entry = Entry::new(&self.app, name);
        entry
            .and_then(|entry| entry.set_secret(secret))
            .map_err(refused)
    }

    fn delete(&self, name: &str) -> Result<(), Problem> {
        match Entry::new(&self.app, name).and_then(|entry| entry.delete_credential()) {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(error) => Err(refused(error)),
        }
    }
}

/// The key store outside the threads that must not wait: the system may ask for a password first.
#[derive(Clone)]
pub(super) struct Keys(pub(super) Arc<dyn KeyStore>);

impl Keys {
    pub(super) async fn read(&self, name: &'static str) -> Result<Option<Vec<u8>>, Problem> {
        self.run(move |store| store.read(name)).await
    }

    pub(super) async fn write(&self, name: &'static str, secret: Vec<u8>) -> Result<(), Problem> {
        self.run(move |store| store.write(name, &secret)).await
    }

    pub(super) async fn delete(&self, name: &'static str) -> Result<(), Problem> {
        self.run(move |store| store.delete(name)).await
    }

    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&dyn KeyStore) -> Result<T, Problem> + Send + 'static,
    ) -> Result<T, Problem> {
        let store = self.0.clone();
        let done = tokio::task::spawn_blocking(move || work(&*store)).await;
        done.unwrap_or_else(|error| {
            log(&format!("the key store was interrupted: {error}"), &[]);
            Err(Problem::KeyStore)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The build machines with Linux have no key store. There it is run by hand:
    /// `cargo test real_key_store -- --ignored`
    #[test]
    #[cfg_attr(target_os = "linux", ignore = "needs a desktop with a key store")]
    fn real_key_store_keeps_replaces_and_deletes() {
        let store = SystemKeyStore {
            app: format!("de.korrigio.agent.test.{}", uuid::Uuid::new_v4()),
        };
        assert_eq!(store.read("real_key_store"), Ok(None));
        assert_eq!(store.delete("real_key_store"), Ok(()));
        // About as long as a ChatGPT sign-in can be. Windows allows 2,560 bytes.
        for secret in ["ä".repeat(1000), "short".into()] {
            assert_eq!(store.write("real_key_store", secret.as_bytes()), Ok(()));
            assert_eq!(store.read("real_key_store"), Ok(Some(secret.into_bytes())));
        }
        assert_eq!(store.delete("real_key_store"), Ok(()));
        assert_eq!(store.read("real_key_store"), Ok(None));
    }
}
