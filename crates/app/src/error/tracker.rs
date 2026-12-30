//! Why an item was not published in the outside tracker, or tracker settings were not applied.

use thiserror::Error;

use yw_domain::handle::Handle;
use yw_domain::ids::ActionId;
use yw_domain::item::ExternalRef;
use yw_domain::tracker::{ActionState, BoardMismatch, CommentKey, TrackerRepo};

use crate::utc_text::utc_time;

/// Why an item was not published in the outside tracker, or tracker settings were not applied.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TrackerRefused {
    /// The member whose token the write needs has no token yw can use.
    #[error(
        "this project writes to GitHub under each member's own token, and yw has no token of yours it can use, so nothing changed; store one with yw tracker token set"
    )]
    NoToken {
        /// The member.
        member: Handle,
    },
    /// GitHub refused the member's token as yw used it.
    #[error(
        "GitHub refused your token, so nothing changed; make a new one, or sign in again with gh auth login, and store it with yw tracker token set"
    )]
    TokenRefusedNow {
        /// The member.
        member: Handle,
    },
    /// The member the settings name to read the board has no token yw can use.
    #[error(
        "the reader {member} has no GitHub token yw can use, so the settings were not saved; {member} stores one with yw tracker token set, or the settings name another reader"
    )]
    ReaderWithoutToken {
        /// The reader.
        member: Handle,
    },
    /// The member the settings name to read the board is not a member of the project.
    #[error(
        "the reader {member} is not a member of this project, so the settings were not saved; name a member as the reader"
    )]
    ReaderUnknown {
        /// The handle the settings name.
        member: Handle,
    },
    /// GitHub asked yw to slow down for the member's token.
    #[error(
        "GitHub asked yw to slow down for your token, so nothing changed; try again after {}",
        utc_time(*until)
    )]
    Paused {
        /// When yw uses the token again.
        until: time::OffsetDateTime,
    },
    /// The item's issue could not be opened.
    #[error(
        "yw could not open the item's issue on GitHub, so nothing changed; try again in a minute"
    )]
    CallFailed,
    /// This server has no connection that writes to the tracker or reads its boards.
    #[error(
        "this server cannot write to GitHub or read its boards, so a project's tracker cannot be turned on; its operator connects it to GitHub first"
    )]
    NoConnection,
    /// The board, or a repository the settings list, could not be read.
    #[error(
        "yw could not read the GitHub board or a repository the settings list, so the settings were not saved; try again in a minute"
    )]
    BoardUnreachable,
    /// The settings list a repository the applying admin's own token cannot read.
    #[error(
        "your GitHub token cannot read {repo}, so the settings were not saved; yw reads a tracked repository under a member's token only when the admin who lists it can read it too"
    )]
    RepoUnreadable {
        /// The repository.
        repo: TrackerRepo,
    },
    /// The comment key names another filing: another member's, or one on another issue or pull
    /// request.
    #[error(
        "the key {key} names another comment of this project, so nothing was filed; file this comment under a key of its own"
    )]
    KeyTaken {
        /// The key.
        key: CommentKey,
    },
    /// The new label does not name this item's current tracked issue.
    #[error("the issue is not the tracked issue of this item")]
    LabelTarget,
    /// A checked commit must be a full object name.
    #[error("checked_sha must be a full 40- or 64-digit commit name")]
    LabelProof,
    /// The run already filed this event on the item with different facts.
    #[error("this run already filed a different label action for this item and event")]
    LabelConflict,
    /// The settings name a column, a field or a value the board does not offer.
    #[error("{}", mismatch_sentence(.0))]
    UnknownOption(BoardMismatch),
    /// The project writes to no tracker.
    #[error("this project writes its items to no tracker, so the item cannot be published")]
    NoTracker,
    /// The item is closed.
    #[error("this work item is closed, so it is not published")]
    ItemClosed,
    /// The item's reference names something yw does not write to.
    #[error(
        "this item's reference {reference} names no issue of a repository the tracker settings list, so yw does not publish it"
    )]
    Untracked {
        /// The reference.
        reference: ExternalRef,
    },
    /// The project's tracker writes its items, so an import would write them twice.
    #[error(
        "this project's items are kept in step with its GitHub tracker, so the import changed nothing; create or edit items in yw instead"
    )]
    OwnsItems,
    /// The project's tracker reads its pull requests from GitHub itself, so a report of them from
    /// outside would be heard twice.
    #[error(
        "this project reads its pull requests, their merges and their checks from GitHub itself, so the report changed nothing; nothing outside yw needs to send it"
    )]
    OwnsForge,
    /// The repository is not one the tracker settings list.
    #[error(
        "yw writes only to the repositories this project's tracker settings list, and {repo} is not one of them, so nothing was filed"
    )]
    UnknownRepo {
        /// The repository named.
        repo: TrackerRepo,
    },
    /// The project names no tracker, so there is nothing of one to show or change.
    #[error("this project writes its items to no tracker, so there is nothing to show or change")]
    Off,
    /// The action is in a state it is not tried again from.
    #[error(
        "tracker action {action} is {}, so it is not tried again; only a blocked or failed action is",
        state.key()
    )]
    NotRetryable {
        /// The action.
        action: ActionId,
        /// Its state.
        state: ActionState,
    },
    /// The action is in a state it is not cancelled from.
    #[error(
        "tracker action {action} is {}, so it is not cancelled; only an action that waits, is blocked or failed is",
        state.key()
    )]
    NotCancellable {
        /// The action.
        action: ActionId,
        /// Its state.
        state: ActionState,
    },
}

impl TrackerRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NoToken { .. }
            | Self::TokenRefusedNow { .. }
            | Self::ReaderWithoutToken { .. } => "tracker_token_missing",
            Self::Paused { .. }
            | Self::CallFailed
            | Self::NoConnection
            | Self::BoardUnreachable => "tracker_unavailable",
            Self::UnknownOption(_) => "unknown_board_option",
            Self::ReaderUnknown { .. } => "invalid_settings",
            Self::NoTracker | Self::ItemClosed | Self::Untracked { .. } => "not_publishable",
            Self::OwnsItems => "tracker_owns_items",
            Self::OwnsForge => "tracker_owns_forge",
            Self::UnknownRepo { .. } => "unknown_repo",
            Self::RepoUnreadable { .. } => "repo_unreadable",
            Self::KeyTaken { .. } => "comment_key_taken",
            Self::LabelTarget => "tracker_label_target",
            Self::LabelProof => "invalid_request",
            Self::LabelConflict => "tracker_label_conflict",
            Self::Off => "tracker_off",
            Self::NotRetryable { .. } | Self::NotCancellable { .. } => "tracker_action_state",
        }
    }
}

/// The sentence of a name the board does not offer, with what it offers.
fn mismatch_sentence(mismatch: &BoardMismatch) -> String {
    let listed = |offered: &[String]| {
        if offered.is_empty() {
            "none".to_owned()
        } else {
            offered.join(", ")
        }
    };
    match mismatch {
        BoardMismatch::Column { column, offered } => format!(
            "the board has no column '{column}', so the settings were not saved; its columns are {}",
            listed(offered)
        ),
        BoardMismatch::Field { field, offered } => format!(
            "the board has no field '{field}', so the settings were not saved; its fields are {}",
            listed(offered)
        ),
        BoardMismatch::Value {
            field,
            value,
            offered,
        } => format!(
            "the board's field '{field}' has no option for '{value}', so the settings were not saved; its options are {}",
            listed(offered)
        ),
    }
}
