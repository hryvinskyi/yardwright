//! A project that takes no changes any more, as the runs at work in it find out.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

use time::OffsetDateTime;
use yw_client::ClientError;
use yw_domain::handle::Handle;

use super::journal::Journal;
use crate::failure::Failure;
use crate::output::moment;

/// The code of what the server refuses in a project that is to be deleted.
pub(super) const ENDS: &str = "project_ends";
const MOVED: &str = "project_moved";

/// Why the server takes no changes in the project of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Closed {
    /// It is to be deleted.
    Ends {
        at: Option<OffsetDateTime>,
        /// The admin who asked for that; none when the server's operator did.
        by: Option<Handle>,
    },
    /// Another server has it.
    Moved,
}

impl Closed {
    /// What the server refused with `error` when that was the project's state; none for every other error.
    pub(super) fn of(error: &ClientError) -> Option<Self> {
        match error.code() {
            ENDS => Some(Self::Ends {
                at: error.details().and_then(|details| details.at),
                by: error.details().and_then(|details| details.by.clone()),
            }),
            MOVED => Some(Self::Moved),
            _ => None,
        }
    }

    /// Asks the work of the run in `journal` to stop, and says why in its log and at the terminal, unless
    /// it was asked to already.
    pub(super) fn stops(&self, stop: &AtomicBool, journal: &Journal) {
        if stop.swap(true, Ordering::AcqRel) {
            return;
        }
        journal.note(&format!("stop_project {self}"));
        eprintln!("Run {} stops: {self}.", journal.key());
    }
}

impl fmt::Display for Closed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ends { at, by } => {
                f.write_str("its project is to be deleted")?;
                if let Some(at) = at {
                    write!(f, " on {}", moment(*at))?;
                }
                match by {
                    Some(admin) => write!(f, ", as {admin} asked"),
                    None => f.write_str(", as the operator of the server asked"),
                }
            }
            Self::Moved => f.write_str("its project moved to another server"),
        }
    }
}

/// `failure`, followed by where the work of the run in `journal` stays when the reason is that its project
/// takes no changes any more. The path is for this machine alone.
pub(super) fn with_what_stays(failure: Failure, journal: &Journal) -> Failure {
    let goes_on = match failure.code.as_str() {
        ENDS => format!(
            " If the project is kept, go on by yw run resume {}.",
            journal.key()
        ),
        MOVED => String::new(),
        _ => return failure,
    };
    let Ok(record) = journal.read() else {
        return failure;
    };
    let Some(place) = record.progress.run.workplace() else {
        return failure;
    };
    let said = failure.message.clone();
    let tree = if place.tree.exists() {
        format!(" in {}", place.tree.display())
    } else {
        String::new()
    };
    let stays = format!(
        "What run {} did stays on this machine, on the branch {}{tree}.{goes_on}",
        journal.key(),
        place.branch
    );
    failure.followed_by(&stays).telling(said)
}
