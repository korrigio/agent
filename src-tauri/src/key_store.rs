//! The key store of the system, the only place where secrets are kept: the credential manager on Windows, the keychain
//! on macOS, and the secret service (KWallet, GNOME Keyring) on Linux.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use keyring_core::{CredentialStore, Entry, Error};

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

type Connect = dyn Fn() -> keyring_core::Result<Arc<CredentialStore>> + Send + Sync;

/// The entries of one app.
pub struct SystemKeyStore {
    app: String,
    connect: Box<Connect>,
    /// Kept only as long as it works. The package `keyring` would also keep a failed attempt until the app ends.
    connection: Mutex<Option<Arc<CredentialStore>>>,
}

fn connect_to_system() -> keyring_core::Result<Arc<CredentialStore>> {
    #[cfg(target_os = "linux")]
    let store = zbus_secret_service_keyring_store::Store::new()?;
    #[cfg(target_os = "macos")]
    let store = apple_native_keyring_store::keychain::Store::new()?;
    #[cfg(windows)]
    let store = windows_native_keyring_store::Store::new()?;
    Ok(store)
}

impl SystemKeyStore {
    pub fn new(app: impl Into<String>) -> Self {
        Self {
            app: app.into(),
            connect: Box::new(connect_to_system),
            connection: Mutex::default(),
        }
    }

    fn kept(&self) -> MutexGuard<'_, Option<Arc<CredentialStore>>> {
        let kept = self.connection.lock();
        kept.unwrap_or_else(PoisonError::into_inner)
    }

    fn connected(&self) -> keyring_core::Result<Arc<CredentialStore>> {
        let mut kept = self.kept();
        if let Some(store) = &*kept {
            return Ok(store.clone());
        }
        let store = (self.connect)()?;
        *kept = Some(store.clone());
        Ok(store)
    }

    fn attempt<T>(
        &self,
        name: &str,
        work: impl Fn(&Entry) -> keyring_core::Result<T>,
    ) -> keyring_core::Result<T> {
        let store = self.connected()?;
        let result = Entry::new_in_store(&store, &self.app, name).and_then(|entry| work(&entry));
        if matches!(result, Err(Error::PlatformFailure(_))) {
            // The connection may be what is broken, for example after the key store was started again.
            *self.kept() = None;
        }
        result
    }

    /// Nothing means that there is no such entry. The work can be done twice.
    ///
    /// On Linux a new connection often helps at once: about every 256th is refused by KWallet, because `secret-service`
    /// sends its key without leading zeros, and one is lost when the key store starts again. The other systems have no
    /// connection, and macOS would only ask a teacher again who has just said no.
    fn with_entry<T>(
        &self,
        name: &str,
        work: impl Fn(&Entry) -> keyring_core::Result<T>,
    ) -> Result<Option<T>, Refused> {
        let mut result = self.attempt(name, &work);
        if cfg!(target_os = "linux") && matches!(result, Err(Error::PlatformFailure(_))) {
            eprintln!("the key store failed and is connected again");
            result = self.attempt(name, &work);
        }
        match result {
            Ok(done) => Ok(Some(done)),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(refused(error)),
        }
    }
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
        _ => "for another reason",
    };
    eprintln!("the key store refused: {kind}");
    Refused
}

impl KeyStore for SystemKeyStore {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, Refused> {
        self.with_entry(name, Entry::get_secret)
    }

    fn write(&self, name: &str, secret: &[u8]) -> Result<(), Refused> {
        let written = self.with_entry(name, |entry| entry.set_secret(secret))?;
        written.ok_or_else(|| refused(Error::NoEntry))
    }

    fn delete(&self, name: &str) -> Result<(), Refused> {
        self.with_entry(name, Entry::delete_credential).map(|_| ())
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
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use keyring_core::mock;

    use super::*;

    /// A key store whose connection can fail.
    struct Simulated {
        keys: SystemKeyStore,
        entries: Arc<mock::Store>,
        is_down: Arc<AtomicBool>,
        connections: Arc<AtomicUsize>,
    }

    impl Simulated {
        /// The first connections up to this number are refused.
        fn refusing(first: usize) -> Self {
            let entries = mock::Store::new().unwrap();
            let is_down = Arc::new(AtomicBool::new(false));
            let connections = Arc::new(AtomicUsize::new(0));
            let (store, down, count) = (entries.clone(), is_down.clone(), connections.clone());
            let connect = move || -> keyring_core::Result<Arc<CredentialStore>> {
                let before = count.fetch_add(1, Ordering::SeqCst);
                if before < first || down.load(Ordering::SeqCst) {
                    return Err(failure());
                }
                Ok(store.clone())
            };
            let keys = SystemKeyStore {
                connect: Box::new(connect),
                ..SystemKeyStore::new("test")
            };
            Self {
                keys,
                entries,
                is_down,
                connections,
            }
        }

        /// The next use of this entry fails once.
        fn fail_next(&self, name: &str, error: Error) {
            let store: Arc<CredentialStore> = self.entries.clone();
            let entry = Entry::new_in_store(&store, "test", name).unwrap();
            let entry: &mock::Cred = entry.as_any().downcast_ref().unwrap();
            entry.set_error(error);
        }

        fn connections(&self) -> usize {
            self.connections.load(Ordering::SeqCst)
        }
    }

    fn failure() -> Error {
        Error::PlatformFailure("simulated".into())
    }

    #[test]
    fn a_key_store_that_comes_later_is_found() {
        let simulated = Simulated::refusing(0);
        simulated.is_down.store(true, Ordering::SeqCst);
        assert_eq!(simulated.keys.read("later"), Err(Refused));
        assert_eq!(simulated.keys.write("later", b"new"), Err(Refused));
        let tries = if cfg!(target_os = "linux") { 2 } else { 1 };
        assert_eq!(simulated.connections(), 2 * tries);
        simulated.is_down.store(false, Ordering::SeqCst);
        assert_eq!(simulated.keys.read("later"), Ok(None));
        assert_eq!(simulated.keys.write("later", b"new"), Ok(()));
        assert_eq!(simulated.keys.read("later"), Ok(Some(b"new".into())));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn one_refused_connection_is_not_noticed() {
        let simulated = Simulated::refusing(1);
        assert_eq!(simulated.keys.write("one", b"new"), Ok(()));
        assert_eq!(simulated.keys.read("one"), Ok(Some(b"new".into())));
        assert_eq!(simulated.connections(), 2);
    }

    #[test]
    fn only_a_broken_connection_is_replaced() {
        let simulated = Simulated::refusing(0);
        simulated.keys.write("one", b"old").unwrap();
        // The teacher said no. Nobody asks them again by itself.
        simulated.fail_next("one", Error::NoStorageAccess("simulated".into()));
        assert_eq!(simulated.keys.read("one"), Err(Refused));
        assert_eq!(simulated.connections(), 1);

        simulated.fail_next("one", failure());
        let written = simulated.keys.write("one", b"new");
        let (result, secret) = if cfg!(target_os = "linux") {
            (Ok(()), b"new")
        } else {
            (Err(Refused), b"old")
        };
        assert_eq!(written, result);
        assert_eq!(simulated.keys.read("one"), Ok(Some(secret.into())));
        assert_eq!(simulated.connections(), 2);
    }

    /// The build machines with Linux have no key store. There it is run by hand:
    /// `cargo test real_key_store -- --ignored`
    #[test]
    #[cfg_attr(target_os = "linux", ignore = "needs a desktop with a key store")]
    fn real_key_store_keeps_replaces_and_deletes() {
        let store = SystemKeyStore::new(format!("de.korrigio.agent.test.{}", uuid::Uuid::new_v4()));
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
