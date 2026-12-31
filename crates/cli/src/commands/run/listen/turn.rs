//! Which process listens in a checkout: one at a time.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read as _, Write as _};

use yw_client::state::StateDir;
use yw_domain::session::CheckoutToken;

use crate::commands::lock::release_named;
use crate::failure::Failure;

/// The turn to listen in a checkout, which one process has.
pub(super) struct Turn(File);

impl Turn {
    pub(super) fn take(state: &StateDir, checkout: &CheckoutToken) -> Result<Self, Failure> {
        let unusable = |error: io::Error| {
            Failure::config(
                "listener_lock",
                format!("The lock of this checkout's listener cannot be used: {error}."),
            )
        };
        let path = state
            .lock_file(&format!("run-listen-{checkout}"))
            .map_err(unusable)?;
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(unusable)?;
        match file.try_lock() {
            Ok(()) => {
                file.set_len(0).map_err(unusable)?;
                writeln!(file, "{}", std::process::id()).map_err(unusable)?;
                Ok(Self(file))
            }
            Err(TryLockError::WouldBlock) => {
                let mut holder = String::new();
                let by = match file.read_to_string(&mut holder) {
                    Ok(_) if !holder.trim().is_empty() => format!("process {}", holder.trim()),
                    Ok(_) | Err(_) => "another process".to_owned(),
                };
                Err(Failure::refused(
                    "already_listening",
                    format!("This checkout listens already, in {by}."),
                ))
            }
            Err(TryLockError::Error(error)) => Err(unusable(error)),
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        release_named(&self.0);
    }
}
