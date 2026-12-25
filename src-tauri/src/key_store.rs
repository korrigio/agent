//! The key store of the system, the only place where secrets are kept: the credential manager on Windows, the keychain
//! on macOS, and the secret service (KWallet, GNOME Keyring) on Linux.

use std::sync::Arc;

use keyring::{Entry, Error};

/// The key store does not open, or it refused.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Refused;

pub trait KeyStore: Send + Sync + 'static {
    /// Nothing means that there is no such entry.
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, Refused>;
    fn write(&self, name: &str, secret: &[u8]) -> Result<(), Refused>;
    /// Also succeeds if there is no such entry.
    fn delete(&self, name: &str) -> Result<(), Refused>;
}

/// The AI accounts and the timetable use the same one.
impl<T: KeyStore + ?Sized> KeyStore for Arc<T> {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, Refused> {
        (**self).read(name)
    }

    fn write(&self, name: &str, secret: &[u8]) -> Result<(), Refused> {
        (**self).write(name, secret)
    }

    fn delete(&self, name: &str) -> Result<(), Refused> {
        (**self).delete(name)
    }
}

/// The entries of one app.
pub struct SystemKeyStore {
    pub app: String,
}

/// Logs only what kind of error it is: some carry the content of the entry, and the text of the system can repeat it.
pub(crate) fn refused(error: Error) -> Refused {
    let kind = match error {
        Error::PlatformFailure(_) => "the system failed",
        Error::NoStorageAccess(_) => "it cannot be opened",
        Error::BadEncoding(_) | Error::BadDataFormat(..) => "an entry is damaged",
        Error::BadStoreFormat(_) => "it is damaged",
        Error::TooLong(..) => "an entry is too long",
        Error::Ambiguous(_) => "an entry is there twice",
        Error::NoDefaultStore => "there is none",
        _ => "for another reason",
    };
    eprintln!("the key store refused: {kind}");
    Refused
}

impl KeyStore for SystemKeyStore {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, Refused> {
        match Entry::new(&self.app, name).and_then(|entry| entry.get_secret()) {
            Ok(secret) => Ok(Some(secret)),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(refused(error)),
        }
    }

    fn write(&self, name: &str, secret: &[u8]) -> Result<(), Refused> {
        let entry = Entry::new(&self.app, name);
        entry
            .and_then(|entry| entry.set_secret(secret))
            .map_err(refused)
    }

    fn delete(&self, name: &str) -> Result<(), Refused> {
        match Entry::new(&self.app, name).and_then(|entry| entry.delete_credential()) {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(error) => Err(refused(error)),
        }
    }
}

/// The key store outside the threads that must not wait: the system may ask for a password first.
#[derive(Clone)]
pub(crate) struct Keys(pub(crate) Arc<dyn KeyStore>);

impl Keys {
    pub(crate) async fn read(&self, name: &'static str) -> Result<Option<Vec<u8>>, Refused> {
        self.run(move |store| store.read(name)).await
    }

    pub(crate) async fn write(&self, name: &'static str, secret: Vec<u8>) -> Result<(), Refused> {
        self.run(move |store| store.write(name, &secret)).await
    }

    pub(crate) async fn delete(&self, name: &'static str) -> Result<(), Refused> {
        self.run(move |store| store.delete(name)).await
    }

    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&dyn KeyStore) -> Result<T, Refused> + Send + 'static,
    ) -> Result<T, Refused> {
        let store = self.0.clone();
        let done = tokio::task::spawn_blocking(move || work(&*store)).await;
        done.unwrap_or_else(|error| {
            eprintln!("the key store was interrupted: {}", error.is_panic());
            Err(Refused)
        })
    }
}

/// The key store in memory. It can be made to refuse.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Memory {
    pub(crate) entries: std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>,
    pub(crate) locked: std::sync::atomic::AtomicBool,
}

#[cfg(test)]
impl Memory {
    fn open(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, std::collections::HashMap<String, Vec<u8>>>, Refused>
    {
        if self.locked.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(Refused);
        }
        Ok(self.entries.lock().unwrap())
    }

    pub(crate) fn put(&self, name: &str, entry: &str) {
        let mut entries = self.entries.lock().unwrap();
        entries.insert(name.into(), entry.into());
    }

    pub(crate) fn get(&self, name: &str) -> Option<String> {
        let entries = self.entries.lock().unwrap();
        let entry = entries.get(name).cloned();
        entry.map(|entry| String::from_utf8(entry).unwrap())
    }
}

#[cfg(test)]
impl KeyStore for Memory {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, Refused> {
        Ok(self.open()?.get(name).cloned())
    }

    fn write(&self, name: &str, secret: &[u8]) -> Result<(), Refused> {
        self.open()?.insert(name.into(), secret.into());
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), Refused> {
        self.open()?.remove(name);
        Ok(())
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
