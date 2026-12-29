//! Showing the person what a run wrote.

use std::sync::Arc;

use super::journaling::{Book, Journaling};
use super::person::PersonDesk;
use super::vault_desk::VaultDesk;
use super::{Dependencies, SecretError};
use crate::model::{JournalEvent, RunId};
use crate::ports::{Authenticator, OutputStore, OutputStoreError, OutputWindow, Withdrawal};

/// Shows the private output of a run to the person, in a window of the host process. The one who asked
/// for it learns only that it was shown.
pub struct OpenOutput {
    vault: Arc<VaultDesk>,
    person: Arc<PersonDesk>,
    journal: Arc<Journaling>,
    outputs: Arc<dyn OutputStore>,
    authenticator: Arc<dyn Authenticator>,
    window: Arc<dyn OutputWindow>,
}

impl OpenOutput {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            vault: deps.vault.clone(),
            person: deps.person.clone(),
            journal: deps.journal.clone(),
            outputs: deps.outputs.clone(),
            authenticator: deps.authenticator.clone(),
            window: deps.output_window.clone(),
        }
    }

    /// Opens the output of `run` once the person authenticated. They are asked only for one that is
    /// there.
    ///
    /// # Errors
    /// [`SecretError::UnknownOutput`], [`SecretError::Declined`], [`SecretError::Busy`],
    /// [`SecretError::Journal`], [`SecretError::Output`], [`SecretError::NoWindow`] and
    /// [`SecretError::Vault`]. Nothing was shown then.
    pub fn execute(&self, run: RunId, withdrawal: &Withdrawal) -> Result<(), SecretError> {
        let turn = self.person.turn(withdrawal)?;
        // To set a secret takes a turn too, so neither the key nor the output goes while this one lasts.
        let document = self.vault.step().open()?;
        let document = document.ok_or(SecretError::UnknownOutput(run))?;
        let output =
            self.outputs
                .read(run, document.output_key())
                .map_err(|error| match error {
                    OutputStoreError::Absent => SecretError::UnknownOutput(run),
                    error @ (OutputStoreError::Unreadable | OutputStoreError::Unavailable(_)) => {
                        SecretError::Output(error)
                    }
                })?;

        let reason = format!("show the private output of the run {run}");
        turn.ask(|limit, withdrawal| self.authenticator.confirm(&reason, limit, withdrawal))?;
        self.journal
            .write(&Book::of(&document), JournalEvent::OutputOpened { run })?;
        Ok(self.window.show(run, &output)?)
    }
}

#[cfg(test)]
mod tests;
