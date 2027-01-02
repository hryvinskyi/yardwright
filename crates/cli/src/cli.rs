//! The command line as clap reads it.

mod admin;
mod candidate;
mod changes;
mod claims;
mod code;
mod compare;
mod extension;
mod init;
mod items;
mod kb;
mod manner;
mod messages;
mod notes;
mod run;
mod secret;
mod slots;
mod tracker;
mod waits;
mod worktrees;

use clap::{Args, Parser, Subcommand};

use yw_domain::item::ItemKey;

pub use admin::{
    AdminCommand, AdminSlotCommand, AdminThreadCommand, InviteAction, InviteArgs, MemberCommand,
    ProjectCommand, ProjectNewArgs, ProjectSetArgs, SettingsCommand, TokenCommand,
};
pub use candidate::CandidateCommand;
#[cfg(unix)]
pub use candidate::{CheckCandidateArgs, ComposeArgs, PublishCandidateArgs};
pub use changes::{
    DoneArgs, EditArgs, HoldArgs, LabelArgs, LiftArgs, LinkArgs, MoveArgs, OrNone, QaArgs,
    ReasonArgs, StageArgs, UnlinkArgs,
};
pub use claims::{
    AskGrantArgs, CheckArgs, ClaimAction, ClaimArgs, GrantArgs, NarrowArgs, ReviewArgs,
    RevokeGrantArgs, TakeoverArgs,
};
pub use code::{
    AdapterCommand, AllowAdapter, CodeCommand, CodeOperation, Elsewhere, MeasureCode, PublishCode,
    RestoreCode, Walk,
};
pub use compare::{CompareCommand, ComparedArgs, OneComparisonArgs, RunComparisonArgs};
pub use extension::{CallExtensionArgs, ExtensionCommand, TestExtensionArgs};
pub use init::InitArgs;
pub use items::{
    DepArgs, DepCommand, HistoryArgs, ItemsArgs, KeyArgs, NewArgs, PageArgs, SearchArgs,
};
pub use kb::{
    KbCommand, KbConflictsArgs, KbEditArgs, KbEraseArgs, KbGetArgs, KbHistoryArgs, KbListArgs,
    KbMoveArgs, KbPutArgs, KbRelatedArgs, KbRemoveArgs, KbRestoreArgs, KbSearchArgs, KbSettleArgs,
};
pub use messages::{
    AckArgs, EscalateArgs, FeedbackCommand, InboxArgs, NotifyArgs, NotifyCommand, ReadArgs,
    SendArgs, ThreadArgs,
};
pub use notes::{
    FileAddArgs, FileCommand, FileGetArgs, FileListArgs, FileRemoveArgs, NewsArgs, NoteArgs,
    ReactArgs,
};
pub use run::{PipelinesLook, RunAction, RunArgs};
pub use secret::{SecretCommand, SecretLogArgs, SecretRulesCommand, SecretRunArgs, SecretUseArgs};
pub use slots::{SlotAsk, SlotCommand, SlotRunArgs, SlotTakeArgs, SlotTakeoverArgs, SlotTestArgs};
pub use tracker::{TrackerCommand, TrackerCommentArgs, TrackerTokenCommand};
pub use waits::MAX_WORKTREE_WAIT;
pub use worktrees::{
    WorktreeBeatArgs, WorktreeCommand, WorktreePrepareArgs, WorktreeReleaseArgs, WorktreeTakeArgs,
};

/// Claim work, check edits and talk to the people and agents working on the same repositories.
#[derive(Debug, Parser)]
#[command(name = "yw", version)]
pub struct Cli {
    /// Print every answer as JSON on standard output.
    #[arg(long, global = true)]
    pub json: bool,
    /// What to do.
    #[command(subcommand)]
    pub command: Invocation,
}

/// Every command: the ones that run on their own, and the ones that talk to the server.
#[derive(Debug, Subcommand)]
pub enum Invocation {
    /// Explore the code of a checkout without a server, or what the team published of it.
    #[command(flatten)]
    Code(CodeOperation),
    /// Refuse a change that raises a count which may only go down, as `.yw-ratchet.toml` says: silenced
    /// warnings, the entries of a baseline. Needs no server.
    Ratchet(RatchetArgs),
    /// Answer an agent host's hook: read its input on standard input, print its reply. Always
    /// succeeds; a problem is a line in the reply, never a refusal.
    Hook(HookArgs),
    /// Show the agent hosts this yw supports, what each can carry, and what this machine has
    /// for them.
    Doctor(DoctorArgs),
    /// Look at a project: what it consists of, and which of its own commands would judge the work of a run.
    /// Runs nothing of the project, and needs no server.
    Init(InitArgs),
    /// Run a program with a secret that nobody but the program gets: a person at this Mac sets the
    /// values and approves the runs, in windows of the host process of yw secret.
    #[command(subcommand)]
    Secret(SecretCommand),
    /// Try an extension that judges work: look whether it can be plugged in, and have it judge a tree.
    /// Needs no server and no project.
    #[command(subcommand)]
    Extension(ExtensionCommand),
    /// Make one call of an extension. yw starts this itself.
    #[cfg(unix)]
    #[command(hide = true)]
    ExtensionHost(ExtensionHostArgs),
    /// The commands that talk to the server.
    #[command(flatten)]
    Service(Command),
}

/// `yw ratchet`.
#[derive(Debug, Args)]
pub struct RatchetArgs {
    /// Measure the change from the commit where it left this revision.
    #[arg(long, default_value = "origin/HEAD", value_name = "REVISION")]
    pub base: String,
}

/// `yw doctor`.
#[derive(Debug, Args)]
pub struct DoctorArgs {
    /// Clear what yw remembers of this project on this computer and can ask the server for again. The
    /// sign-in, the runs and the worktrees stay.
    #[arg(long)]
    pub reset_state: bool,
    /// Go ahead without asking.
    #[arg(long, requires = "reset_state")]
    pub yes: bool,
}

/// `yw extension-host`.
#[cfg(unix)]
#[derive(Debug, Args)]
pub struct ExtensionHostArgs {
    /// The call, as yw writes it.
    pub call: String,
}

/// `yw hook`.
#[derive(Debug, Args)]
pub struct HookArgs {
    /// The agent host (`neutral`, …).
    pub host: String,
    /// The host's event, as its hook configuration names it.
    pub event: String,
}

/// The commands that talk to the server.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Sign in: read a token from standard input, check it, and store it for its project.
    Login(LoginArgs),
    /// Show who the stored token signs in as, and where.
    Whoami,
    /// Open the board in your browser, signed in as you, or the window of one work item.
    Open(OpenArgs),
    /// Try yw on this computer: start a server for you alone in a container, with this repository as its
    /// project, sign in and open the board. Run again, it starts the same server with its data.
    Try(TryArgs),
    /// Show the live and stale claims and the areas they hold.
    Status,
    /// List work items in queue order, a page at a time.
    Items(ItemsArgs),
    /// Show the work you can pick up now, soonest first, a page at a time, and why the other open
    /// items among them wait.
    Ready(PageArgs),
    /// Show a work item as an agent reads it: its fields, summary, claim, holds, pull requests,
    /// links, evidence and newest notes.
    Item(KeyArgs),
    /// Change a work item's fields, for a reason.
    Edit(EditArgs),
    /// Move a work item in the queue, for a reason.
    Move(MoveArgs),
    /// Hold a work item until another item gets somewhere, a commit is deployed, or a person
    /// lifts the hold.
    Hold(HoldArgs),
    /// Lift one of a work item's holds, for a reason.
    Lift(LiftArgs),
    /// Add a note to a work item: what you found, decided or did; or change or delete one you wrote.
    Note(NoteArgs),
    /// React to a note of a work item, or take your reaction back.
    React(ReactArgs),
    /// Attach files to a work item, read one of them, or remove one.
    #[command(subcommand)]
    File(FileCommand),
    /// Read and write the documents of the project, each with all its versions.
    #[command(subcommand, hide = true)]
    Kb(KbCommand),
    /// Follow a work item: `yw news` tells you what others do to it.
    Follow(KeyArgs),
    /// Follow a work item no longer, until you follow it again.
    Unfollow(KeyArgs),
    /// Show what others did to the work items you follow, newest first: what you have not read.
    News(NewsArgs),
    /// Show the project's labels, or make, change or delete one. `yw new` and `yw edit` put a label
    /// on a work item.
    Label(LabelArgs),
    /// Move a claimed work item's work to another stage, for a reason.
    Stage(StageArgs),
    /// Record what the QA check of a work item came to: passed, failed or blocked.
    Qa(QaArgs),
    /// Drop an open work item nobody will do, for a reason.
    Drop(ReasonArgs),
    /// Publish a work item in the project's tracker: open its issue now, under your own token.
    Publish(KeyArgs),
    /// Link a work item to another: same, follow_up, sibling, twin, found_at or differs.
    Link(LinkArgs),
    /// Take back a link between two work items, for a reason; a same link stays.
    Unlink(UnlinkArgs),
    /// Show a work item's history, newest first, a page at a time.
    History(HistoryArgs),
    /// Record or remove that a work item is blocked by another.
    #[command(subcommand)]
    Dep(DepCommand),
    /// Create a work item, after saying how it relates to each open item like it; or show the one
    /// its reference already names.
    New(Box<NewArgs>),
    /// Find work items by their words and, when the server has a model, by their meaning.
    Search(SearchArgs),
    /// Claim a work item, or renew your claim, with the areas you will change; `yw claim review`
    /// records the pull request of a claim you hold, and `yw claim narrow` gives areas of it up.
    Claim(Box<ClaimArgs>),
    /// Take over another member's stale claim; yw tells them why, in your words or its own.
    Takeover(TakeoverArgs),
    /// Release your claim; the item is open again.
    Release(KeyArgs),
    /// Complete your claim; the item is done. With `--evidence`, the file's text is kept on the
    /// item as the proof; an item already done takes it as further evidence.
    Done(DoneArgs),
    /// Check whether you may edit paths, or warn about the changes of a range of commits.
    Check(CheckArgs),
    /// Let another member edit inside an area you hold, for their work item.
    Grant(GrantArgs),
    /// Ask whoever holds an area for a grant there, for your claim on a work item.
    AskGrant(AskGrantArgs),
    /// Revoke a grant: one you gave, one yw gave on your behalf, or, as an admin, any grant.
    RevokeGrant(RevokeGrantArgs),
    /// Start a conversation with members or with the whole project.
    Send(SendArgs),
    /// List the conversations waiting for you.
    Inbox(InboxArgs),
    /// Show a conversation and its messages.
    Thread(ThreadArgs),
    /// Mark a conversation read, every message yw wrote to you, or every conversation about a
    /// work item.
    Read(ReadArgs),
    /// Acknowledge a message that asks for it, once you have read it.
    Ack(AckArgs),
    /// Ask the project's arbiters to settle what you and another member's agent do not agree on:
    /// who goes first on a work item, a slot, or a conversation left unanswered.
    Escalate(EscalateArgs),
    /// List where yw tells you when something waits for you and none of your sessions showed it
    /// (Slack, Telegram, email), set one of them, confirm it with the code yw sends, or remove
    /// one.
    Notify(NotifyArgs),
    /// Tell the project's admins that a refusal of yw was wrong, or that you resolved a rebase
    /// conflict by hand.
    #[command(subcommand)]
    Feedback(FeedbackCommand),
    /// Take, wait for and release slots: short holds on shared actions (a deploy, a release, a
    /// migration) that one member does at a time.
    #[command(subcommand)]
    Slot(SlotCommand),
    /// Store, check or clear the GitHub token yw acts on GitHub with in your name.
    #[command(subcommand)]
    Tracker(TrackerCommand),
    /// Take, release, list and prepare the worktrees this checkout lends its agents: a fixed pool
    /// beside it, one holder each, declared by the [worktrees] table of .git/yw/worktrees.toml.
    #[command(subcommand)]
    Worktree(WorktreeCommand),
    /// Hand a work item to agents: one implements it in a tree of its own, the checks of
    /// .git/yw/run.toml judge it, another reviews it, and yw opens the pull request. `yw run
    /// status`, `resume` and `log` follow runs on this machine.
    Run(Box<RunArgs>),
    /// Put together changes that are to go out at once, as .git/yw/release.toml says, check what they
    /// make, and learn which of them break it.
    #[command(subcommand)]
    Candidate(CandidateCommand),
    /// Have several configurations of agents do the same tasks, whose outcome is known, and see which
    /// of them does more of them, in what time and for how much. yw itself sends nothing from this
    /// machine meanwhile: it pushes nothing and asks no server.
    #[command(subcommand)]
    Compare(CompareCommand),
    /// Send a heartbeat and refresh what this machine remembers about the project, as far as
    /// each is due.
    Sync(SyncArgs),
    /// Serve the same operations as tools over the Model Context Protocol on standard input and
    /// output, for an agent that can call tools.
    Mcp(McpArgs),
    /// Replace this yw with a newer release, checked against the release key built into it.
    SelfUpdate(SelfUpdateArgs),
    /// Manage the project (admins only).
    #[command(subcommand)]
    Admin(AdminCommand),
}

/// `yw mcp`.
#[derive(Debug, Args)]
pub struct McpArgs {
    /// The agent host that starts the server. A host that can wake a session waiting for its
    /// person gets what it needs for that when `YW_PUSH_TO_IDLE=1` is set for the session;
    /// otherwise the server is the same for every host.
    #[arg(long)]
    pub host: Option<String>,
}

/// `yw sync`.
#[derive(Debug, Args)]
pub struct SyncArgs {
    /// The agent host whose session the heartbeat is for.
    #[arg(long, requires = "session")]
    pub host: Option<String>,
    /// The host's id of that session.
    #[arg(long, requires = "host")]
    pub session: Option<String>,
    /// Refresh everything, due or not.
    #[arg(long)]
    pub force: bool,
    /// Print nothing.
    #[arg(long)]
    pub quiet: bool,
    /// Also ask the server, at most once a day, which yw it recommends, and install it when it
    /// is newer than this one.
    #[arg(long)]
    pub update: bool,
    /// Send a heartbeat, due or not, when this machine counted refusals or failures it has not
    /// reported yet. Without `--host` and `--session` the heartbeat names no checkout.
    #[arg(long)]
    pub report: bool,
    /// Send the session's heartbeat when it is due and nothing else, waiting up to ten seconds
    /// for another sync of the project to end: what a hook starts for its session when another
    /// session's sync runs or ran a moment ago.
    #[arg(long, conflicts_with_all = ["force", "update"])]
    pub heartbeat_only: bool,
}

/// `yw self-update`.
#[derive(Debug, Args)]
pub struct SelfUpdateArgs {
    /// The release to install (1.2.3 or v1.2.3); the newest when absent. Never an older one.
    #[arg(long)]
    pub version: Option<String>,
}

/// `yw open`.
#[derive(Debug, Args)]
pub struct OpenArgs {
    /// The item whose window to open: its local id (`12`) or its reference (`gh:acme/api#42`); the
    /// board alone when absent.
    #[arg(value_parser = ItemKey::parse)]
    pub key: Option<ItemKey>,
    /// Print the link instead of opening it. It works once, for one minute, for whoever opens it
    /// first, so it is printed at a terminal only.
    #[arg(long)]
    pub print: bool,
}

/// `yw try`.
#[derive(Debug, Args)]
pub struct TryArgs {
    /// Go ahead without asking.
    #[arg(long)]
    pub yes: bool,
    /// Stop the server; its data stays.
    #[arg(long, conflicts_with = "remove")]
    pub stop: bool,
    /// Remove the server, its data, the sign-in and the settings file, for good.
    #[arg(long)]
    pub remove: bool,
}

/// `yw login`.
#[derive(Debug, Args)]
pub struct LoginArgs {
    /// The server, when no `.yw.toml` names it.
    #[arg(long)]
    pub server: Option<String>,
    /// Keep the token in the operating system's credential store instead of the credentials file.
    #[arg(long)]
    pub keychain: bool,
}

#[cfg(test)]
mod tests;
