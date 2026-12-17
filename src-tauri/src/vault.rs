//! Passwords kept by the keychain of the system: Windows Credential Manager,
//! the macOS keychain, or the kernel keyring on Linux.

use keyring::Entry;
use ops_core::{Error, Result, database::Vault};

pub struct Keychain {
    /// Groups the entries of Ops Manager; another one for each data folder,
    /// so test instances keep their own.
    service: String,
}

impl Keychain {
    pub fn new(service: String) -> Self {
        Self { service }
    }

    fn entry(&self, key: &str) -> Result<Entry> {
        Entry::new(&self.service, key).map_err(failure)
    }
}

impl Vault for Keychain {
    fn get(&self, key: &str) -> Result<Option<String>> {
        match self.entry(key)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(failure(error)),
        }
    }

    fn set(&self, key: &str, secret: &str) -> Result<()> {
        self.entry(key)?.set_password(secret).map_err(failure)
    }

    fn delete(&self, key: &str) -> Result<()> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(failure(error)),
        }
    }
}

fn failure(error: keyring::Error) -> Error {
    Error::Database(format!("The keychain of the system refused: {error}"))
}
