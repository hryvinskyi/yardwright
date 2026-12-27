//! Why a use case refused or failed, each cause with a stable code.

use thiserror::Error;

use yw_domain::claim::{ClaimRefused, ForceReleaseRefused, HolderOnly, TakeoverRefused};
use yw_domain::delivery::DeliveryRefused;
use yw_domain::dependency::DependencyRefused;
use yw_domain::edit::EditCheckRefused;
use yw_domain::escalation::EscalationRefused;
use yw_domain::grant::{AskRefused, GrantRefused, RevokeRefused};
use yw_domain::handle::Handle;
use yw_domain::ids::{
    ActionId, EventId, FileId, GrantId, ItemId, MessageId, NoteId, RunAskId, RunOrderId, SessionId,
    ThreadId,
};
use yw_domain::import::BatchRefused;
use yw_domain::item::{
    CreateRefused, ExternalRef, FileRefused, ItemError, ItemStatus, NoteRefused, ParentRefused,
};
use yw_domain::member::ExternalLogin;
use yw_domain::message::{AckRefused, ImportanceLimited, RecipientsError};
use yw_domain::notify::{AddressError, ConfirmRefused};
use yw_domain::repo::RepoId;
use yw_domain::review::{DropRefused, ReviewRefused};
use yw_domain::run::RunKey;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::order::{OrderRefusal, RunOrder};
use yw_domain::run::pipeline::PipelineName;
use yw_domain::run::view::PictureDigest;
use yw_domain::run::words::WordsRefused;
use yw_domain::session::HostName;
use yw_domain::settings::{AreaLookupError, SettingsError};
use yw_domain::slot::{BeatRefused, SlotRefused};
use yw_domain::tracker::{ActionState, BoardMismatch, CommentKey, TrackerRepo};
use yw_domain::wide::WideScopeError;
use yw_domain::worktree::WorktreeRefused;

use crate::named::Refusal;
use crate::ports::{SealError, SimilarityError, StoreError, TrackerOff};
use crate::public_url::PublicUrl;
use crate::token::TokenPrefix;
use crate::use_cases::SimilarCandidate;
use yw_domain::project::ProjectSlug;

/// What a request named that does not exist in the caller's project. A record of another project is
/// reported the same way, so the answer never confirms that it exists.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Missing {
    /// No such work item.
    #[error("there is no work item {0}")]
    Item(ItemId),
    /// No such note on the item asked for.
    #[error("there is no note {0} on the item")]
    Note(NoteId),
    /// No such file on the item asked for, or one the caller is not told of.
    #[error("there is no file {0} on the item")]
    File(FileId),
    /// No current run question owned by the caller.
    #[error("there is no current run question at that turn")]
    RunQuestion,
    /// No run of that key belonging to the caller.
    #[error("there is no run {0} of yours")]
    Run(RunKey),
    /// No such picture of a run, or one the caller is not told of.
    #[error("there is no picture {0} of that run")]
    RunPicture(PictureDigest),
    /// Nothing of that id the caller asked of a machine of theirs.
    #[error("there is no run order {0} of yours")]
    RunOrder(RunOrderId),
    /// Nothing of that id the caller asked of the machine of a run of theirs, or no longer.
    #[error(
        "nothing is asked under {0} of the machine of a run of yours; an ask is kept for a minute"
    )]
    RunAsk(RunAskId),
    /// No such thread, or one the caller may not read.
    #[error("there is no thread {0}")]
    Thread(ThreadId),
    /// No such message, or one in a thread the caller may not read.
    #[error("there is no message {0}")]
    Message(MessageId),
    /// No such grant.
    #[error("there is no grant {0}")]
    Grant(GrantId),
    /// No member of that handle.
    #[error("there is no member '{0}'")]
    Member(Handle),
    /// No session of that id belonging to the caller.
    #[error("there is no session {0} of yours; register the session first")]
    Session(SessionId),
    /// No token of that prefix.
    #[error("there is no token starting with {0}")]
    Token(TokenPrefix),
    /// No project of that slug.
    #[error("there is no project '{0}'")]
    Project(ProjectSlug),
    /// No repository of that id or remote path.
    #[error("the project lists no repository '{0}'")]
    Repository(String),
    /// No branch of that name.
    #[error("'{0}' is not a branch")]
    Branch(String),
    /// No write to the tracker of that id in the project.
    #[error("there is no tracker action {0}")]
    Action(ActionId),
}

/// A record that would duplicate one that exists.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Duplicate {
    /// A project of that slug exists.
    #[error("a project '{0}' already exists")]
    Project(ProjectSlug),
    /// A member of that handle exists in the project.
    #[error("the handle '{0}' is taken in this project")]
    Handle(Handle),
}

/// Why a member's token for the outside tracker was not stored, or cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TrackerTokenRefused {
    /// The server keeps no tokens.
    #[error(transparent)]
    Off(#[from] TrackerOff),
    /// GitHub refused the token.
    #[error(
        "GitHub refused this token, so nothing was stored; make a new one, or sign in again with gh auth login, and set it again"
    )]
    Refused,
    /// GitHub could not be asked about the token.
    #[error(
        "yw could not reach GitHub to check this token, so nothing was stored; try again in a minute"
    )]
    Unavailable,
    /// The token reports its scopes and lacks some yw needs.
    #[error(
        "this token lacks the {} yw needs, so nothing was stored; add {} with gh auth refresh -s {} and set the token again",
        scopes_named(missing),
        if missing.len() == 1 { "it" } else { "them" },
        missing.join(",")
    )]
    ScopeMissing {
        /// The scopes it lacks.
        missing: Vec<&'static str>,
    },
    /// Another member of the project stores a token of the same login.
    #[error(
        "another member of this project stores a token that signs in to GitHub as {login}; each member stores a token of their own"
    )]
    LoginTaken {
        /// The login.
        login: ExternalLogin,
    },
    /// The token signs in as another login than the one the member is known by.
    #[error(
        "this token signs in to GitHub as {login}, but you are known here as {recorded}; set a token of {recorded}"
    )]
    LoginMismatch {
        /// The login the token signs in as.
        login: ExternalLogin,
        /// The login the member is known by.
        recorded: ExternalLogin,
    },
}

impl TrackerTokenRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Off(_) => "tracker_off",
            Self::Refused => "token_refused",
            Self::Unavailable => "tracker_unavailable",
            Self::ScopeMissing { .. } => "token_scope_missing",
            Self::LoginTaken { .. } => "token_login_taken",
            Self::LoginMismatch { .. } => "token_login_mismatch",
        }
    }
}

/// Why nothing was asked of a member's machine, or a machine was not given what was asked of it.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RunOrderRefused {
    /// The machine it is for does not listen.
    #[error("{}", nobody_listens(host.as_ref()))]
    NobodyListens {
        /// The machine, when yw knows which one it is.
        host: Option<HostName>,
    },
    /// The machine names no such profile, or names it no more.
    #[error("{host} names no profile {profile} for its agents, so no run was started")]
    ProfileUnknown {
        /// The machine.
        host: HostName,
        /// The profile that was asked for.
        profile: ProfileName,
    },
    /// The machine offers no such pipeline, offers it no more, or its description does not fit.
    #[error("{host} offers no pipeline {pipeline} that a run can follow, so no run was started")]
    PipelineUnknown {
        /// The machine.
        host: HostName,
        /// The pipeline that was asked for.
        pipeline: PipelineName,
    },
    /// The same was asked already, or the run is asked to stop.
    #[error(
        "what you asked {host} to do here is still open; take it back, or wait until it is done"
    )]
    Open {
        /// The machine that was asked.
        host: HostName,
    },
    /// The run is over.
    #[error("run {run} is over, so there is nothing to stop or to go on with")]
    RunOver {
        /// The run.
        run: RunKey,
    },
    /// The machine is carrying it out.
    #[error("{host} is doing this already, so it cannot be taken back")]
    Taken {
        /// The machine.
        host: HostName,
    },
    /// It is not this checkout's to carry out or to answer, or no longer.
    #[error("this order is no longer there for this checkout to carry out")]
    Gone,
    /// It was taken without the key of the run it begins, or with one it has no use for.
    #[error("a start is taken with the key yw made for its run, and any other order with none")]
    Key,
    /// Another member holds the item.
    #[error("{holder} holds this item, so no run was started on it")]
    Held {
        /// Who holds it.
        holder: Handle,
    },
    /// The caller holds the item.
    #[error("you hold this item yourself, so no run was started on it; release it first")]
    OwnClaim,
    /// A run of the caller is at work on the item.
    #[error("your run {run}{} is at work on this item, so no other was started", on_host(host.as_ref()))]
    AtWork {
        /// The run.
        run: RunKey,
        /// The machine it works on, when its reports name one.
        host: Option<HostName>,
    },
    /// The item no longer says what it said when the run was asked for.
    #[error(
        "the item changed after you read it for this run, so the run was not started; look at the item and ask again"
    )]
    Changed,
}

impl RunOrderRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NobodyListens { .. } => "nobody_listens",
            Self::ProfileUnknown { .. } => "run_profile_unknown",
            Self::PipelineUnknown { .. } => "run_pipeline_unknown",
            Self::Open { .. } => "run_order_open",
            Self::RunOver { .. } => "run_over",
            Self::Taken { .. } => "run_order_taken",
            Self::Gone => "run_order_gone",
            Self::Key => "invalid_request",
            Self::Held { .. } | Self::OwnClaim => "run_item_held",
            Self::AtWork { .. } => "run_at_work",
            Self::Changed => "run_item_changed",
        }
    }

    /// Why `order` was left as it is.
    pub(crate) fn of(refusal: OrderRefusal, order: &RunOrder) -> Self {
        let host = || order.host.clone();
        match refusal {
            OrderRefusal::Gone => Self::Gone,
            OrderRefusal::Key => Self::Key,
            OrderRefusal::Open => Self::Open { host: host() },
            OrderRefusal::Taken => Self::Taken { host: host() },
        }
    }
}

/// Why nothing was said to a run of the caller's.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RunWordsRefused {
    /// The run is over.
    #[error("run {run} is over, so its agent will not hear this")]
    Over {
        /// The run.
        run: RunKey,
    },
    /// Its agent waits for an answer.
    #[error("the agent of run {run} waits for an answer to its questions; answer them instead")]
    Asks {
        /// The run.
        run: RunKey,
    },
    /// Others wait to be heard.
    #[error(
        "run {run} has not heard what you said before; change or take that back, or wait until it is heard"
    )]
    Others {
        /// The run.
        run: RunKey,
    },
    /// The run has what was to be changed or taken back.
    #[error(
        "run {run} has heard that already, so it cannot be changed; say something more instead"
    )]
    Taken {
        /// The run.
        run: RunKey,
    },
}

impl RunWordsRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Over { .. } => "run_over",
            Self::Asks { .. } => "run_asks",
            Self::Others { .. } => "run_words_wait",
            Self::Taken { .. } => "run_words_heard",
        }
    }

    /// Why nothing was said to `run`.
    pub(crate) const fn of(refused: WordsRefused, run: RunKey) -> Self {
        match refused {
            WordsRefused::Over => Self::Over { run },
            WordsRefused::Asks => Self::Asks { run },
            WordsRefused::Others => Self::Others { run },
            WordsRefused::Taken => Self::Taken { run },
        }
    }
}

/// Why a picture of a run is not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RunPictureRefused {
    /// The story of the run does not name it, or no longer.
    #[error("the story of the run names no such picture now")]
    NotNamed,
    /// The bytes are not those of the picture the story names.
    #[error("the picture sent is not the one the story names: its bytes, width or height differ")]
    Mismatch,
    /// The bytes are no picture.
    #[error("what was sent is not a PNG picture")]
    NotAPicture,
}

impl RunPictureRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(self) -> &'static str {
        match self {
            Self::NotNamed => "picture_not_named",
            Self::Mismatch => "picture_mismatch",
            Self::NotAPicture => "not_a_picture",
        }
    }
}

/// The sentence of a machine that does not listen.
fn nobody_listens(host: Option<&HostName>) -> String {
    let (nobody, there) = match host {
        Some(host) => (format!("{host} does not listen now"), "there"),
        None => (
            "no machine of yours listens for this now".to_owned(),
            "on it",
        ),
    };
    format!("{nobody}; start yw run listen {there} and ask again")
}

/// Where a run works, when its machine is known: ` on alice-mac`.
fn on_host(host: Option<&HostName>) -> String {
    host.map(|host| format!(" on {host}")).unwrap_or_default()
}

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

/// The scopes as a sentence names them: `the project scope`, `the repo and project scopes`.
fn scopes_named(missing: &[&str]) -> String {
    match missing {
        [one] => format!("the {one} scope"),
        more => format!("the {} scopes", more.join(" and ")),
    }
}

/// Why a use case refused or failed. [`AppError::code`] names each cause in a stable form; the
/// `Display` text is a sentence for the person who asked.
#[derive(Debug, Error)]
pub enum AppError {
    /// The token or browser session is unknown, malformed, revoked or expired. Every cause reads
    /// the same.
    #[error("the token is not valid; sign in again with a current token")]
    Unauthorized,
    /// The caller's role does not allow this.
    #[error("your role in this project does not allow this")]
    Forbidden,
    /// The request names something the project does not have.
    #[error(transparent)]
    NotFound(Missing),
    /// The request would duplicate a record.
    #[error(transparent)]
    Duplicate(Duplicate),
    /// The item is done or dropped.
    #[error("this work item is closed; it can no longer be claimed")]
    ItemClosed {
        /// Its status.
        status: ItemStatus,
    },
    /// A recipient is an integration, which receives no message.
    #[error("'{0}' is an integration and receives no messages")]
    NotARecipient(Handle),
    /// Only the author of a message may see whom it reached.
    #[error("only the author of a message can see who read and acknowledged it")]
    NotAuthor,
    /// The acknowledgement was refused.
    #[error(transparent)]
    Ack(#[from] AckRefused),
    /// A delivery of a message or an offer was refused.
    #[error(transparent)]
    Delivery(#[from] DeliveryRefused),
    /// The member wrote as many high or urgent messages within the hour as the project allows.
    #[error(
        "{0}; send this one as normal, or send it as {importance} after {frees}",
        importance = "high or urgent",
        frees = utc_clock(.0.frees_at)
    )]
    ImportanceLimited(#[from] ImportanceLimited),
    /// The claim was refused; the refusal carries the handle of the member in the way.
    #[error(transparent)]
    Claim(#[from] Refusal<ClaimRefused>),
    /// An answer to a run leaves one of its questions open, or takes a choice the agent did not offer.
    #[error("each question needs one of the answers it offers, or words of your own")]
    RunAnswerIncomplete,
    /// A different answer is already queued for the run turn.
    #[error("this run turn already has a different answer")]
    RunNoteChanged,
    /// The caller's session does not match the managed run key.
    #[error("the session does not identify this run")]
    RunSessionMismatch,
    /// A machine of the caller was not asked, or was not given what was asked of it.
    #[error(transparent)]
    RunOrder(#[from] RunOrderRefused),
    /// Nothing was said to a run of the caller's, or what was said stays as it is.
    #[error(transparent)]
    RunWords(#[from] RunWordsRefused),
    /// A picture of a run of the caller's is not taken.
    #[error(transparent)]
    RunPicture(#[from] RunPictureRefused),
    /// The run session has no live worktree hold for the item.
    #[error("the run needs a live managed worktree hold for this item")]
    RunWorktreeRequired,
    /// The takeover was refused; the refusal carries the handle of the member in the way.
    #[error(transparent)]
    Takeover(#[from] Refusal<TakeoverRefused>),
    /// The release or completion was refused; the refusal carries the holder's handle.
    #[error(transparent)]
    HolderOnly(#[from] Refusal<HolderOnly>),
    /// The forced release was refused.
    #[error(transparent)]
    ForceRelease(#[from] ForceReleaseRefused),
    /// Recording a pull request on a claim was refused; the refusal carries the handle of the
    /// member in the way and the reference of their item.
    #[error(transparent)]
    Review(#[from] Refusal<ReviewRefused>),
    /// The run no longer identifies the current claim or a settled pull request of that claim.
    #[error("the run's recorded claim or pull request could not be verified")]
    RunReviewChanged,
    /// The original claim still awaits the project's report of a delivering merge.
    #[error("retry settlement after the project tracker or an authorized import reports the merge")]
    RunMergePending,
    /// Removing a pull request from a claim was refused.
    #[error(transparent)]
    DropPr(#[from] Refusal<DropRefused>),
    /// A slot request was refused; the refusal carries the handle of the member in the way.
    #[error(transparent)]
    Slot(#[from] Refusal<SlotRefused>),
    /// A run's heartbeat found its hold gone; the refusal carries the handle of who holds it now.
    #[error(transparent)]
    Beat(#[from] Refusal<BeatRefused>),
    /// A request about a worktree of a pool was refused.
    #[error(transparent)]
    Worktree(#[from] WorktreeRefused),
    /// The grant was refused.
    #[error(transparent)]
    Grant(#[from] GrantRefused),
    /// The revocation was refused.
    #[error(transparent)]
    Revoke(#[from] RevokeRefused),
    /// Asking for a grant was refused.
    #[error(transparent)]
    AskGrant(#[from] AskRefused),
    /// The item may not be created.
    #[error(transparent)]
    Create(#[from] CreateRefused),
    /// Open items are similar to the new one, and the request does not say how it relates to
    /// these.
    #[error("{}", similar_sentence(similar.len()))]
    SimilarItems {
        /// The similar open items not answered, most similar first.
        similar: Vec<SimilarCandidate>,
    },
    /// The dependency may not be added.
    #[error(transparent)]
    Dependency(#[from] DependencyRefused),
    /// The item may not be part of the other.
    #[error(transparent)]
    Parent(#[from] ParentRefused),
    /// The note is not changed or deleted.
    #[error(transparent)]
    Note(#[from] NoteRefused),
    /// The file is not attached, not sent with a note or not removed.
    #[error(transparent)]
    File(#[from] FileRefused),
    /// A value of an item is invalid, or the change asked of it is refused.
    #[error(transparent)]
    Item(#[from] ItemError),
    /// The import batch is refused as a whole.
    #[error(transparent)]
    Batch(#[from] BatchRefused),
    /// A request named a repository the project does not list.
    #[error("this project lists no repository '{repo}'; name one it lists")]
    UnlistedRepository {
        /// The repository as the request named it.
        repo: String,
    },
    /// Two names of one repository were given two different branches.
    #[error("the repository {repo} is named twice with two different branches; name one")]
    BranchNamedTwice {
        /// The repository both names resolve to.
        repo: RepoId,
    },
    /// An area named in the request does not resolve.
    #[error(transparent)]
    Area(#[from] AreaLookupError),
    /// The wide scope asked for cannot be made.
    #[error(transparent)]
    Wide(#[from] WideScopeError),
    /// The settings document is invalid.
    #[error(transparent)]
    Settings(#[from] SettingsError),
    /// The edit check cannot be answered.
    #[error(transparent)]
    EditCheck(#[from] EditCheckRefused),
    /// The message names no recipient.
    #[error(transparent)]
    Recipients(#[from] RecipientsError),
    /// The escalation was refused.
    #[error(transparent)]
    Escalation(#[from] EscalationRefused),
    /// The subject has an escalation that no arbiter has settled yet.
    #[error(
        "this is escalated already, in conversation {thread}; follow the arbiters' answer there instead of escalating again"
    )]
    AlreadyEscalated {
        /// The conversation of the escalation that stands.
        thread: ThreadId,
    },
    /// The project moved to another server: here it answers questions and takes no change.
    #[error("{}", moved_sentence(to.as_ref()))]
    ProjectMoved {
        /// The address it moved to; `None` when the move named none.
        to: Option<PublicUrl>,
    },
    /// An admin asked to remove themself.
    #[error("you cannot remove yourself from the project; another admin, or the operator, can")]
    SelfRemoval,
    /// A reader's cursor is behind events the retention removed: what it missed cannot be read
    /// any more.
    #[error(
        "events after this cursor were removed by the retention; read the current state again, then follow the log from event {through}"
    )]
    CursorExpired {
        /// The newest event removed.
        through: EventId,
    },
    /// The server sends on no channel of the kind asked for.
    #[error(
        "this server cannot tell you through that kind of channel; pick another, or ask its operator to set it up"
    )]
    ChannelUnavailable,
    /// The channel did not take the confirmation code sent to the address.
    #[error("yw could not reach that address; check it and set the channel again")]
    ChannelUnreachable,
    /// The address is not one of that kind of channel; the error names the rule it breaks.
    #[error(transparent)]
    ChannelAddressInvalid(#[from] AddressError),
    /// The code is wrong.
    #[error("that code is wrong; tries left: {left}")]
    ConfirmWrong {
        /// The fewest tries left on the channels waiting for a code.
        left: u32,
    },
    /// The code is no longer valid.
    #[error("that code has expired; set the channel again for a new one")]
    ConfirmExpired,
    /// The code is wrong and no try is left: the pending channel ended.
    #[error("that code is wrong and no try is left; set the channel again for a new code")]
    ConfirmExhausted,
    /// None of the caller's channels waits for a code.
    #[error("none of your channels waits for a code; set one first")]
    NothingToConfirm,
    /// A code was sent for this kind of channel less than a minute ago.
    #[error(
        "a code was sent for this channel less than a minute ago; ask for a new one after {at}",
        at = utc_time(*.retry_at)
    )]
    CodeTooSoon {
        /// When a new code may be asked for.
        retry_at: time::OffsetDateTime,
    },
    /// The stored settings no longer parse with the rule kinds this deployment knows.
    #[error("the service could not complete the request; an admin needs to check the settings")]
    StoredSettings(#[source] SettingsError),
    /// A member's token for the outside tracker was refused, or the server keeps none.
    #[error(transparent)]
    TrackerToken(#[from] TrackerTokenRefused),
    /// The item was not published in the tracker, or the tracker settings were not applied.
    #[error(transparent)]
    Tracker(#[from] TrackerRefused),
    /// The item's issue was opened and stored, and then the request was refused for `refusal`.
    #[error("{refusal}; the item's issue {issue} was opened all the same")]
    PublishedThenRefused {
        /// The issue.
        issue: ExternalRef,
        /// Why the request was refused.
        refusal: Box<AppError>,
    },
    /// A token could not be encrypted for the store.
    #[error("the service could not complete the request; try again")]
    TokenSeal(#[source] SealError),
    /// The store failed.
    #[error("the service could not complete the request; try again")]
    Store(#[from] StoreError),
}

impl AppError {
    /// Whether the change was refused because the project moved to another server. A pass that
    /// meets it ends for that project: there is nothing left to do for it here, and no failure to
    /// report.
    pub const fn is_project_moved(&self) -> bool {
        matches!(self, Self::ProjectMoved { .. })
    }

    /// The cause in a stable `snake_case` form, for clients to act on.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::NotFound(_) => "not_found",
            Self::Duplicate(Duplicate::Project(_)) => "project_exists",
            Self::Duplicate(Duplicate::Handle(_)) => "handle_taken",
            Self::ItemClosed { .. } => "item_closed",
            Self::NotARecipient(_) => "not_a_recipient",
            Self::NotAuthor => "not_author",
            Self::Ack(refused) => match refused {
                AckRefused::NotRequired => "ack_not_required",
                AckRefused::NotRecipient => "not_a_recipient",
            },
            Self::Delivery(refused) => match refused {
                DeliveryRefused::NotRecipient => "not_a_recipient",
                DeliveryRefused::OfferGone => "offer_gone",
                DeliveryRefused::Delivered { .. } => "delivered",
                DeliveryRefused::Reserved { .. } => "reserved",
            },
            Self::ImportanceLimited(_) => "importance_limited",
            Self::RunAnswerIncomplete => "run_answer_incomplete",
            Self::RunNoteChanged => "run_note_changed",
            Self::RunSessionMismatch => "run_session_mismatch",
            Self::RunWorktreeRequired => "run_worktree_required",
            Self::RunOrder(refused) => refused.code(),
            Self::RunWords(refused) => refused.code(),
            Self::RunPicture(refused) => refused.code(),
            Self::Claim(refused) => match refused.reason {
                ClaimRefused::RunConflict => "run_claim_conflict",
                ClaimRefused::HeldBy { .. } => "held",
                ClaimRefused::Stale { .. } => "stale",
                ClaimRefused::AreaHeld { .. } | ClaimRefused::AreaWaited { .. } => "area_held",
                ClaimRefused::KindFixed { .. } => "kind_fixed",
                ClaimRefused::UnknownArea { .. } => "unknown_area",
                ClaimRefused::WideOverlap { .. } => "wide_overlap",
                ClaimRefused::WideAndHeld { .. } => "wide_and_held",
            },
            Self::Takeover(refused) => match refused.reason {
                TakeoverRefused::NothingToTake => "nothing_to_take",
                TakeoverRefused::OwnClaim => "own_claim",
                TakeoverRefused::NotStale { .. } => "not_stale",
                TakeoverRefused::AreaHeld { .. } | TakeoverRefused::AreaWaited { .. } => {
                    "area_held"
                }
                TakeoverRefused::UnknownArea { .. } => "unknown_area",
                TakeoverRefused::WideOverlap { .. } => "wide_overlap",
                TakeoverRefused::WideAndHeld { .. } => "wide_and_held",
            },
            Self::HolderOnly(refused) => match refused.reason {
                HolderOnly::NoClaim => "no_claim",
                HolderOnly::NotHolder { .. } => "not_holder",
            },
            Self::ForceRelease(refused) => match refused {
                ForceReleaseRefused::NotAdmin => "forbidden",
                ForceReleaseRefused::NoClaim => "no_claim",
            },
            Self::Review(refused) => match &refused.reason {
                ReviewRefused::HolderOnly(HolderOnly::NoClaim) => "no_claim",
                ReviewRefused::HolderOnly(HolderOnly::NotHolder { .. }) => "not_holder",
                ReviewRefused::Stale => "claim_stale",
                ReviewRefused::RecordedElsewhere { .. } => "pr_recorded",
                ReviewRefused::UnknownRepository { .. } => "unlisted_repository",
            },
            Self::RunReviewChanged => "run_review_changed",
            Self::RunMergePending => "run_merge_pending",
            Self::DropPr(refused) => match &refused.reason {
                DropRefused::HolderOnly(HolderOnly::NoClaim) => "no_claim",
                DropRefused::HolderOnly(HolderOnly::NotHolder { .. }) => "not_holder",
                DropRefused::NotRecorded { .. } => "pr_not_recorded",
            },
            Self::Slot(refused) => match refused.reason {
                SlotRefused::UnknownSlot { .. } => "unknown_slot",
                SlotRefused::HoldsOther { .. } => "holds_other_slot",
                SlotRefused::NotHeld => "slot_not_held",
                SlotRefused::NotHolder { .. } => "not_holder",
                SlotRefused::RunEnded => "run_ended",
                SlotRefused::NotWaiting => "not_waiting",
                SlotRefused::OwnHold => "own_hold",
                SlotRefused::NotStalled { .. } => "not_stalled",
            },
            Self::Beat(refused) => match refused.reason {
                BeatRefused::TakenOver { .. } => "taken_over",
                BeatRefused::Ended => "run_ended",
            },
            Self::Worktree(refused) => match refused {
                WorktreeRefused::NoNames | WorktreeRefused::NamedTwice { .. } => {
                    "worktree_names_invalid"
                }
                WorktreeRefused::NotHeld => "worktree_not_held",
            },
            Self::Grant(refused) => match refused {
                GrantRefused::SelfGrant => "self_grant",
                GrantRefused::UnknownArea { .. } => "unknown_area",
                GrantRefused::NotHolder { .. } => "not_holder",
                GrantRefused::GranteeHasNoClaim => "grantee_has_no_claim",
            },
            Self::Revoke(RevokeRefused::NotGrantor) => "not_grantor",
            Self::AskGrant(AskRefused::NoLiveClaim) => "grantee_has_no_claim",
            Self::Create(CreateRefused::UnlistedRepository { .. })
            | Self::UnlistedRepository { .. } => "unlisted_repository",
            Self::Create(CreateRefused::RepositoryDiffers { .. }) => "repository_differs_from_ref",
            Self::SimilarItems { .. } => "similar_items_need_answers",
            Self::BranchNamedTwice { .. } => "invalid_request",
            Self::Dependency(refused) => match refused {
                DependencyRefused::SelfDependency => "self_dependency",
                DependencyRefused::Cycle => "dependency_cycle",
            },
            Self::Parent(refused) => match refused {
                ParentRefused::Itself => "own_parent",
                ParentRefused::Cycle => "parent_cycle",
            },
            Self::Note(refused) => match refused {
                NoteRefused::NotYours => "forbidden",
                NoteRefused::Stays(_) => "note_stays",
                NoteRefused::EditedMeanwhile => "note_edited_meanwhile",
            },
            Self::File(refused) => match refused {
                FileRefused::Empty | FileRefused::KeyTaken => "invalid_request",
                FileRefused::TooLarge => "file_too_large",
                FileRefused::TooMany { .. } | FileRefused::TooManyOnNote => "too_many_files",
                FileRefused::Gone { .. } => "file_gone",
                FileRefused::Full { .. } => "files_full",
                FileRefused::NotYours => "forbidden",
            },
            Self::Item(refused) => refused.code(),
            Self::Batch(refused) => match refused {
                BatchRefused::TooMany { .. } => "batch_too_large",
                BatchRefused::CompleteWithoutSource => "invalid_batch",
                BatchRefused::Duplicate { .. } => "duplicate_ref",
            },
            Self::Wide(WideScopeError::NoAreas) => "invalid_wide",
            Self::Area(refused) => match refused {
                AreaLookupError::Malformed { .. } => "invalid_area",
                AreaLookupError::NotFound { .. } => "unknown_area",
                AreaLookupError::Ambiguous { .. } => "ambiguous_area",
            },
            Self::Settings(_) => "invalid_settings",
            Self::EditCheck(EditCheckRefused::UnknownRepo { .. }) => "unknown_repo",
            Self::Recipients(RecipientsError::Empty) => "no_recipients",
            Self::Escalation(EscalationRefused::NoArbiters) => "no_arbiters",
            Self::AlreadyEscalated { .. } => "already_escalated",
            Self::ProjectMoved { .. } => "project_moved",
            Self::SelfRemoval => "self_removal",
            Self::CursorExpired { .. } => "cursor_expired",
            Self::ChannelUnavailable => "channel_unavailable",
            Self::ChannelUnreachable => "channel_unreachable",
            Self::ChannelAddressInvalid(_) => "channel_address_invalid",
            Self::ConfirmWrong { .. } => "confirm_wrong",
            Self::ConfirmExpired => "confirm_expired",
            Self::ConfirmExhausted => "confirm_exhausted",
            Self::NothingToConfirm => "nothing_to_confirm",
            Self::CodeTooSoon { .. } => "code_too_soon",
            Self::TrackerToken(refused) => refused.code(),
            Self::Tracker(refused) => refused.code(),
            Self::PublishedThenRefused { refusal, .. } => refusal.code(),
            Self::StoredSettings(_) | Self::TokenSeal(_) | Self::Store(_) => "internal",
        }
    }
}

impl From<ConfirmRefused> for AppError {
    fn from(refused: ConfirmRefused) -> Self {
        match refused {
            ConfirmRefused::Expired => Self::ConfirmExpired,
            ConfirmRefused::Exhausted => Self::ConfirmExhausted,
            ConfirmRefused::Wrong { left } => Self::ConfirmWrong { left },
        }
    }
}

/// A time to the second as a sentence names it: `14:05:09 UTC`.
pub(crate) fn utc_time(at: time::OffsetDateTime) -> String {
    let at = at.to_offset(time::UtcOffset::UTC);
    format!("{:02}:{:02}:{:02} UTC", at.hour(), at.minute(), at.second())
}

/// A time as a sentence names it: `14:05 UTC`.
fn utc_clock(at: time::OffsetDateTime) -> String {
    let at = at.to_offset(time::UtcOffset::UTC);
    format!("{:02}:{:02} UTC", at.hour(), at.minute())
}

impl From<SimilarityError> for AppError {
    fn from(error: SimilarityError) -> Self {
        match error {
            SimilarityError::Store(error) => Self::Store(error),
        }
    }
}

/// The sentence of a change refused because the project moved, to this address when one is known.
fn moved_sentence(to: Option<&PublicUrl>) -> String {
    match to {
        Some(to) => {
            format!("this project moved to {to}; here it can only be read, so work on it there")
        }
        None => "this project moved to another server; here it can only be read, so ask its admin for the new address".to_owned(),
    }
}

/// The sentence of a creation refused until `count` similar open items are answered.
fn similar_sentence(count: usize) -> String {
    let items = if count == 1 {
        "1 open item looks like this one".to_owned()
    } else {
        format!("{count} open items look like this one")
    };
    format!(
        "{items}; say how the new work relates to each (same, follow_up, sibling, twin or differs) and send it again"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_importance_limit_says_when_it_frees_up() {
        let frees_at = time::OffsetDateTime::UNIX_EPOCH
            + time::Duration::hours(10)
            + time::Duration::seconds(42 * 60 + 7);
        let error = AppError::from(ImportanceLimited {
            limit: 10,
            frees_at,
        });
        assert_eq!(error.code(), "importance_limited");
        assert_eq!(
            error.to_string(),
            "you sent 10 high or urgent messages within the last hour, as many as this project allows; send this one as normal, or send it as high or urgent after 10:42 UTC"
        );
    }

    #[test]
    fn a_store_failure_tells_nothing_of_its_cause() {
        let error = AppError::Store(StoreError::Corrupt {
            what: "claims row 7: areas column".to_owned(),
        });
        assert_eq!(error.code(), "internal");
        assert!(!error.to_string().contains("claims row"));
    }

    #[test]
    fn a_worktree_refusal_has_a_code_of_its_own() {
        let name = yw_domain::worktree::WorktreeName::parse("worktree1").unwrap();
        let cases = [
            (WorktreeRefused::NoNames, "worktree_names_invalid"),
            (
                WorktreeRefused::NamedTwice { worktree: name },
                "worktree_names_invalid",
            ),
            (WorktreeRefused::NotHeld, "worktree_not_held"),
        ];
        for (refused, code) in cases {
            assert_eq!(AppError::from(refused).code(), code);
        }
        assert_eq!(
            AppError::from(WorktreeRefused::NotHeld).to_string(),
            "that worktree is not held"
        );
    }

    #[test]
    fn unauthorized_reads_the_same_for_every_cause() {
        assert_eq!(AppError::Unauthorized.code(), "unauthorized");
        assert_eq!(
            AppError::Unauthorized.to_string(),
            "the token is not valid; sign in again with a current token"
        );
    }
}
