//! The credential store of the operating system, as a [`SecretStore`].

use std::sync::Arc;

use super::{CredentialKey, SecretStore};
use crate::token::Token;

/// The operating system's credential store, under one service name: the macOS Keychain, the
/// Windows Credential Manager, the Secret Service on Linux.
#[derive(Debug)]
pub struct OsKeychain {
    service: &'static str,
}

impl OsKeychain {
    /// The store's entries filed under `service`.
    pub fn new(service: &'static str) -> Self {
        Self { service }
    }

    fn entry(&self, key: &CredentialKey) -> Result<keyring_core::Entry, String> {
        let store = native_store()?;
        store
            .build(self.service, &key.account(), None)
            .map_err(|error| error.to_string())
    }
}

impl SecretStore for OsKeychain {
    fn read(&self, key: &CredentialKey) -> Result<Option<Token>, String> {
        match self.entry(key)?.get_password() {
            Ok(text) => Token::parse(&text)
                .map(Some)
                .map_err(|error| error.to_string()),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn write(&self, key: &CredentialKey, token: &Token) -> Result<(), String> {
        self.entry(key)?
            .set_password(token.expose())
            .map_err(|error| error.to_string())
    }

    fn remove(&self, key: &CredentialKey) -> Result<(), String> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

#[cfg(target_os = "macos")]
fn native_store() -> Result<Arc<keyring_core::CredentialStore>, String> {
    apple_native_keyring_store::keychain::Store::new()
        .map(|store| store as Arc<keyring_core::CredentialStore>)
        .map_err(|error| error.to_string())
}

#[cfg(windows)]
fn native_store() -> Result<Arc<keyring_core::CredentialStore>, String> {
    windows_native_keyring_store::Store::new()
        .map(|store| store as Arc<keyring_core::CredentialStore>)
        .map_err(|error| error.to_string())
}

#[cfg(target_os = "linux")]
fn native_store() -> Result<Arc<keyring_core::CredentialStore>, String> {
    dbus_secret_service_keyring_store::Store::new()
        .map(|store| store as Arc<keyring_core::CredentialStore>)
        .map_err(|error| error.to_string())
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
fn native_store() -> Result<Arc<keyring_core::CredentialStore>, String> {
    Err("this operating system has no credential store yw can use".to_owned())
}
