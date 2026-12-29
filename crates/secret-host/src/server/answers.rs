//! What the use cases give, as the socket's messages say it.

use std::error::Error;
use std::iter;

use yw_secret::model::{Declined, JournalReading, shown};
use yw_secret::ports::{JournalUnavailable, OutputStoreError, VaultError};
use yw_secret::use_cases::SecretError;
use yw_secret::wire::{Answer, ErrorCode, LogAnswer, MAX_MESSAGE_BYTES, Problem};

use crate::{Fault, HostError};

/// What an answer takes beside the entries of a journal, at the most.
const AROUND_ENTRIES: usize = 1024;

/// The answer that something was not done.
pub(super) fn failed(code: ErrorCode, message: &str) -> Answer {
    Answer::Failed(Problem {
        code,
        message: message.to_owned(),
    })
}

/// What the one who asked is told of `error`: its own sentence, and nothing of what caused it.
pub(super) fn problem(error: &SecretError) -> Problem {
    let of_the_journal = if let SecretError::Journal(error) = error {
        too_large(error)
    } else {
        None
    };
    Problem {
        code: code(error),
        message: of_the_journal.unwrap_or_else(|| error.to_string()),
    }
}

fn code(error: &SecretError) -> ErrorCode {
    match error {
        SecretError::Declined(declined) => match declined {
            Declined::Refused => ErrorCode::Refused,
            Declined::TimedOut => ErrorCode::TimedOut,
            Declined::Withdrawn => ErrorCode::Withdrawn,
            Declined::Unavailable => ErrorCode::PersonUnavailable,
        },
        SecretError::Busy => ErrorCode::Busy,
        SecretError::UnknownSecret(_) => ErrorCode::UnknownSecret,
        SecretError::UnknownRule(_) => ErrorCode::UnknownRule,
        SecretError::UnknownOutput(_) => ErrorCode::UnknownOutput,
        SecretError::CannotBind(_) => ErrorCode::CannotBind,
        SecretError::Changed(_) => ErrorCode::Changed,
        SecretError::NotStarted(_) => ErrorCode::NotStarted,
        SecretError::Vault(error) => match error {
            VaultError::Lost => ErrorCode::VaultLost,
            VaultError::Locked => ErrorCode::VaultLocked,
            VaultError::Refused => ErrorCode::VaultRefused,
            VaultError::Damaged(_) => ErrorCode::VaultDamaged,
            VaultError::Absent | VaultError::Unavailable(_) => ErrorCode::VaultUnavailable,
        },
        SecretError::Journal(_) => ErrorCode::JournalUnavailable,
        SecretError::Output(error) => match error {
            OutputStoreError::Absent => ErrorCode::UnknownOutput,
            OutputStoreError::Unreadable => ErrorCode::UnreadableOutput,
            OutputStoreError::Unavailable(_) => ErrorCode::Internal,
        },
        SecretError::NoWindow(_) => ErrorCode::PersonUnavailable,
        SecretError::Random(_) => ErrorCode::Internal,
    }
}

/// The one failure the person has to do something about that only its path tells: nothing runs until
/// the file is gone.
fn too_large(error: &JournalUnavailable) -> Option<String> {
    let HostError::Refused {
        path,
        fault: Fault::TooMuch,
    } = error.0.downcast_ref::<HostError>()?
    else {
        return None;
    };
    Some(format!(
        "the journal has grown too large, and nothing runs until you move it away: {}",
        shown(&path.to_string_lossy())
    ))
}

/// Whether `error` is of the host process itself, and not an answer of the person or a mistake in the
/// request. Any program could fill the log with those.
pub(super) fn is_fault(error: &SecretError) -> bool {
    match error {
        SecretError::Declined(declined) => *declined == Declined::Unavailable,
        SecretError::Output(error) => !matches!(error, OutputStoreError::Absent),
        SecretError::NotStarted(_)
        | SecretError::Vault(_)
        | SecretError::Journal(_)
        | SecretError::NoWindow(_)
        | SecretError::Random(_) => true,
        SecretError::Busy
        | SecretError::UnknownSecret(_)
        | SecretError::UnknownRule(_)
        | SecretError::UnknownOutput(_)
        | SecretError::CannotBind(_)
        | SecretError::Changed(_) => false,
    }
}

/// For a program that did not start, the last cause alone: those before it can name a file the program
/// was started with, which is one of its arguments. None for any other error, whose causes are all for
/// the log.
pub(super) fn cause(error: &SecretError) -> Option<String> {
    let SecretError::NotStarted(error) = error else {
        return None;
    };
    let error: &(dyn Error + 'static) = &**error;
    let last = iter::successors(Some(error), |&error| error.source()).last()?;
    Some(match last.downcast_ref::<HostError>() {
        Some(HostError::Refused { fault, .. }) => format!("a file of the run {fault}"),
        _ => last.to_string(),
    })
}

/// The journal as one answer: the newest entries, as many as there is room for, and how many older ones
/// are left out.
pub(super) fn newest(reading: JournalReading) -> LogAnswer {
    let mut entries = reading.entries;
    let mut room = MAX_MESSAGE_BYTES - AROUND_ENTRIES;
    let kept = entries
        .iter()
        .rev()
        .take_while(|entry| {
            // With the comma after it.
            let length = serde_json::to_vec(entry).map_or(usize::MAX, |text| text.len() + 1);
            let left = room.checked_sub(length);
            room = left.unwrap_or_default();
            left.is_some()
        })
        .count();
    let left_out = entries.len() - kept;
    LogAnswer {
        entries: entries.split_off(left_out),
        left_out: left_out.try_into().unwrap_or(u64::MAX),
        chain: reading.chain,
    }
}

#[cfg(test)]
mod tests;
