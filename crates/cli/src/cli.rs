//! The command line as clap reads it.

mod secret;

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use clap::{ArgGroup, Args, Parser, Subcommand, ValueEnum};

use yw_client::ClientOptions;
use yw_domain::commit::CommitSha;
use yw_domain::escalation::EscalationReason;
use yw_domain::handle::Handle;
use yw_domain::ids::{FileId, GrantId, MessageId, NoteId, ThreadId};
use yw_domain::item::{
    Environment, ExternalRef, ItemKey, ItemStatus, LinkKind, Priority, Reaches, Reaction, Severity,
    SimilarAnswer, Stage, Title,
};
use yw_domain::member::{DisplayName, ExternalLogin, Role};
use yw_domain::message::{Importance, Subject};
use yw_domain::notify::ChannelKind;
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;
use yw_domain::report::RefusalId;
use yw_domain::review::PrRef;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::pipeline::PipelineName;
use yw_domain::settings::parse_duration;
use yw_domain::slot::{Purpose, SlotName};
use yw_domain::worktree::{AgentKey, WorktreeName};
use yw_run::RunKey;
use yw_run::output::OutputNumber;

use crate::commands::work::branch::NamedBranch;

pub use secret::{SecretCommand, SecretLogArgs, SecretRulesCommand, SecretRunArgs, SecretUseArgs};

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
    /// Answer an agent host's hook: read its input on standard input, print its reply. Always
    /// succeeds; a problem is a line in the reply, never a refusal.
    Hook(HookArgs),
    /// Show the agent hosts this yw supports, what each can carry, and what this machine has
    /// for them.
    Doctor,
    /// Run a program with a secret that nobody but the program gets: a person at this Mac sets the
    /// values and approves the runs, in windows of the host process of yw secret.
    #[command(subcommand)]
    Secret(SecretCommand),
    /// The commands that talk to the server.
    #[command(flatten)]
    Service(Command),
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
    /// Follow a work item: `yw news` tells you what others do to it.
    Follow(KeyArgs),
    /// Follow a work item no longer, until you follow it again.
    Unfollow(KeyArgs),
    /// Show what others did to the work items you follow, newest first: what you have not read.
    News(NewsArgs),
    /// Move a claimed work item's work to another stage, for a reason.
    Stage(StageArgs),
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

impl Command {
    /// Whether the command, once done, starts the background sync that sends what the hooks
    /// counted and no heartbeat carried yet: every command but the sync itself, the tool server,
    /// which runs for a whole session, `self-update`, which replaces the binary such a sync would
    /// run, the commands of `yw run` that only look at what is on this machine, and the pre-push
    /// check while the guard is switched off.
    pub fn reports_after(&self, switched_off: bool) -> bool {
        match self {
            Self::Sync(_) | Self::Mcp(_) | Self::SelfUpdate(_) => false,
            Self::Run(args)
                if matches!(
                    args.action,
                    Some(RunAction::Preflight | RunAction::Pipelines | RunAction::Log { .. })
                ) =>
            {
                false
            }
            Self::Check(args) => !(args.push && switched_off),
            _ => true,
        }
    }

    /// Whether an agent host reads the command's standard streams: the tool server speaks its
    /// protocol on them, so nothing else may be written there.
    pub fn speaks_to_an_agent_host(&self) -> bool {
        matches!(self, Self::Mcp(_))
    }

    /// The time limits of the command's requests. A person who runs a command and watches it
    /// waits longer, and a repeatable request of theirs is sent once more when its connection is
    /// lost; the background sync, the tool server an agent calls, and the checks git's hooks run
    /// (`--push`, `--git-range`) keep the short limits the caller waiting on them allows.
    pub fn client_options(&self) -> ClientOptions {
        match self {
            Self::Sync(_) | Self::Mcp(_) => ClientOptions::default(),
            Self::Check(args) if args.push || args.git_range.is_some() => ClientOptions::default(),
            _ => ClientOptions::for_person(),
        }
    }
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

/// A state of a work item.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum StatusArg {
    /// Nobody holds it.
    Open,
    /// A member holds it.
    Claimed,
    /// Completed.
    Done,
    /// Given up.
    Dropped,
}

impl From<StatusArg> for ItemStatus {
    fn from(value: StatusArg) -> Self {
        match value {
            StatusArg::Open => Self::Open,
            StatusArg::Claimed => Self::Claimed,
            StatusArg::Done => Self::Done,
            StatusArg::Dropped => Self::Dropped,
        }
    }
}

/// `yw items`.
#[derive(Debug, Args)]
pub struct ItemsArgs {
    /// Only the items you hold.
    #[arg(long, conflicts_with = "holder")]
    pub mine: bool,
    /// Only the items this member holds.
    #[arg(long, value_parser = Handle::parse)]
    pub holder: Option<Handle>,
    /// Only the items in this state.
    #[arg(long, value_enum)]
    pub status: Option<StatusArg>,
    /// Only the items at one of these stages, comma-separated: `open`, `claimed`, `in_review`,
    /// `ready_for_qa`, `closed`.
    #[arg(long, value_parser = Stage::parse, value_delimiter = ',')]
    pub stage: Vec<Stage>,
    /// Only the items whose issue is published in the project's tracker.
    #[arg(long, conflicts_with = "unpublished")]
    pub published: bool,
    /// Only the items not published in the project's tracker.
    #[arg(long)]
    pub unpublished: bool,
    /// Only the items that are part of this one.
    #[arg(long, value_parser = ItemKey::parse)]
    pub parent: Option<ItemKey>,
    /// The page.
    #[command(flatten)]
    pub page: PageArgs,
}

/// Which page of a list to show.
#[derive(Debug, Args)]
pub struct PageArgs {
    /// How many entries the page holds, 1 to 100; 20 unless given.
    #[arg(long)]
    pub limit: Option<usize>,
    /// Where the page starts: the cursor the page before printed.
    #[arg(long)]
    pub cursor: Option<String>,
}

/// `yw edit`.
#[derive(Debug, Args)]
pub struct EditArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The title.
    #[arg(long, value_parser = Title::parse)]
    pub title: Option<Title>,
    /// The priority: 0 to 4, lower is sooner.
    #[arg(long, value_parser = parse_priority)]
    pub priority: Option<Priority>,
    /// The severity, S1 to S4; `none` takes it away.
    #[arg(long, value_parser = parse_severity)]
    pub severity: Option<OrNone<Severity>>,
    /// The module, one the project's settings list; `none` takes it away.
    #[arg(long, value_parser = parse_listed)]
    pub module: Option<OrNone<String>>,
    /// The environment, one the project's settings list; `none` takes it away.
    #[arg(long, value_parser = parse_listed)]
    pub environment: Option<OrNone<String>>,
    /// The work type, one the project's settings list; `none` takes it away.
    #[arg(long, value_parser = parse_listed)]
    pub work_type: Option<OrNone<String>>,
    /// What the item is about; an empty text takes it away.
    #[arg(long)]
    pub summary: Option<String>,
    /// The item it is part of; `none` takes it out of what it is part of.
    #[arg(long, value_parser = parse_parent)]
    pub parent: Option<OrNone<ItemKey>>,
    /// Why you change it.
    #[arg(long)]
    pub reason: String,
}

/// `yw move`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("place").required(true).args(["before", "after", "top", "bottom"])))]
pub struct MoveArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// Just before this item.
    #[arg(long, value_parser = ItemKey::parse)]
    pub before: Option<ItemKey>,
    /// Just after this item.
    #[arg(long, value_parser = ItemKey::parse)]
    pub after: Option<ItemKey>,
    /// Before every item.
    #[arg(long)]
    pub top: bool,
    /// After every item.
    #[arg(long)]
    pub bottom: bool,
    /// Why you move it.
    #[arg(long)]
    pub reason: String,
}

/// `yw hold`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("wait").required(true).args(["until_item", "until_commit", "needs_person"])))]
pub struct HoldArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// Wait until this item reaches the point `--reaches` names; `done` records that the item is
    /// blocked by it.
    #[arg(long, value_parser = ItemKey::parse, requires = "reaches")]
    pub until_item: Option<ItemKey>,
    /// How far that item's work gets: `done`, `merged` or `deployed:<environment>`.
    #[arg(long, value_parser = parse_reaches)]
    pub reaches: Option<String>,
    /// Wait until this commit of a repository, `<repo>@<sha>`, is deployed to `--env`.
    #[arg(long, value_parser = parse_repo_commit, requires = "env")]
    pub until_commit: Option<(RepoId, CommitSha)>,
    /// The environment the commit is deployed to.
    #[arg(long, value_parser = Environment::parse)]
    pub env: Option<Environment>,
    /// Wait until a person decides, and lifts the hold.
    #[arg(long)]
    pub needs_person: bool,
    /// What the hold says to whoever reads why the item waits.
    #[arg(long)]
    pub text: String,
}

/// `yw lift`.
#[derive(Debug, Args)]
pub struct LiftArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The hold's id, as `yw item` shows it.
    pub hold: u64,
    /// Why you lift it.
    #[arg(long)]
    pub reason: String,
}

/// `yw note`.
#[derive(Debug, Args)]
pub struct NoteArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// What the note says.
    #[arg(required_unless_present = "delete")]
    pub text: Option<String>,
    /// Mean it for the item's issue in the tracker too.
    #[arg(long, conflicts_with_all = ["edit", "delete"])]
    pub publish: bool,
    /// Make this note of yours say the text instead: its number, as `yw item` shows it.
    #[arg(long, value_name = "NOTE", value_parser = parse_note)]
    pub edit: Option<NoteId>,
    /// Delete this note of yours and the reactions to it: its number, as `yw item` shows it.
    #[arg(long, value_name = "NOTE", value_parser = parse_note, conflicts_with_all = ["edit", "text"])]
    pub delete: Option<NoteId>,
    /// Attach this file to the note; give it again for each file.
    #[arg(long, value_name = "PATH", conflicts_with_all = ["edit", "delete"])]
    pub attach: Vec<PathBuf>,
}

fn parse_note(text: &str) -> Result<NoteId, String> {
    parse_number(text, "note").map(NoteId)
}

fn output_number(text: &str) -> Result<OutputNumber, String> {
    let number = text.parse::<u32>().ok();
    number
        .and_then(|number| OutputNumber::try_from(number).ok())
        .ok_or_else(|| "an output is named by its number, from 1".to_owned())
}

fn parse_file(text: &str) -> Result<FileId, String> {
    parse_number(text, "file").map(FileId)
}

/// The number of a `what`, as `yw item` shows it.
fn parse_number(text: &str, what: &str) -> Result<u64, String> {
    text.parse::<u64>()
        .ok()
        .filter(|number| *number > 0)
        .ok_or_else(|| format!("'{text}' is not a {what}'s number; numbers are whole"))
}

/// `yw file`.
#[derive(Debug, Subcommand)]
pub enum FileCommand {
    /// Attach files to a work item.
    Add(FileAddArgs),
    /// Show every file of a work item and of the notes on it, each with its number.
    List(FileListArgs),
    /// Write what a file of a work item holds to this machine; a file there already stays as it is.
    Get(FileGetArgs),
    /// Remove a file you attached to a work item; an admin removes any.
    Remove(FileRemoveArgs),
}

/// `yw file add`.
#[derive(Debug, Args)]
pub struct FileAddArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The files, each at most 10 MB.
    #[arg(required = true, value_name = "PATH")]
    pub paths: Vec<PathBuf>,
}

/// `yw file list`.
#[derive(Debug, Args)]
pub struct FileListArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
}

/// `yw file get`.
#[derive(Debug, Args)]
pub struct FileGetArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The file's number, as `yw file list` shows it.
    #[arg(value_parser = parse_file)]
    pub file: FileId,
    /// Where to write it: a path nothing is at yet, or a folder, where it keeps its name.
    #[arg(long, value_name = "PATH")]
    pub to: PathBuf,
}

/// `yw file remove`.
#[derive(Debug, Args)]
pub struct FileRemoveArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The file's number, as `yw file list` shows it.
    #[arg(value_parser = parse_file)]
    pub file: FileId,
}

/// `yw react`.
#[derive(Debug, Args)]
pub struct ReactArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The note's number, as `yw item` shows it.
    #[arg(value_parser = parse_note)]
    pub note: NoteId,
    /// The reaction: `agree`, `done`, `looking` or `thanks`.
    #[arg(value_parser = Reaction::parse)]
    pub reaction: Reaction,
    /// Take the reaction back instead.
    #[arg(long)]
    pub undo: bool,
}

/// `yw news`.
#[derive(Debug, Args)]
pub struct NewsArgs {
    /// What you have read too.
    #[arg(long)]
    pub all: bool,
    /// Mark what is shown as read, once it is shown.
    #[arg(long)]
    pub read: bool,
}

/// `yw stage`.
#[derive(Debug, Args)]
pub struct StageArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The stage: `ready_for_qa`, or `claimed` to take it back; `in_review` comes only from
    /// `yw review`.
    #[arg(value_parser = Stage::parse)]
    pub stage: Stage,
    /// Why you move it.
    #[arg(long)]
    pub reason: String,
    /// Only when the item is at one of these stages, comma-separated; it stays where it is
    /// otherwise.
    #[arg(long, value_parser = Stage::parse, value_delimiter = ',')]
    pub if_stage: Vec<Stage>,
}

/// A work item and the reason of a change that takes nothing else.
#[derive(Debug, Args)]
pub struct ReasonArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// Why.
    #[arg(long)]
    pub reason: String,
}

/// `yw link`.
#[derive(Debug, Args)]
pub struct LinkArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The other item.
    #[arg(value_parser = ItemKey::parse)]
    pub other: ItemKey,
    /// How they relate: `same` (the newer is dropped), `follow_up`, `sibling`, `twin`, `found_at` or `differs`.
    #[arg(value_parser = LinkKind::parse)]
    pub kind: LinkKind,
}

/// `yw unlink`.
#[derive(Debug, Args)]
pub struct UnlinkArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The other item.
    #[arg(value_parser = ItemKey::parse)]
    pub other: ItemKey,
    /// How they relate: `follow_up`, `sibling`, `twin`, `found_at` or `differs`.
    #[arg(value_parser = LinkKind::parse)]
    pub kind: LinkKind,
    /// Why you take it back.
    #[arg(long)]
    pub reason: String,
}

/// `yw history`.
#[derive(Debug, Args)]
pub struct HistoryArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The page.
    #[command(flatten)]
    pub page: PageArgs,
}

/// `yw done`.
#[derive(Debug, Args)]
pub struct DoneArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// A file whose text is the evidence the work is done: what was checked, where, and how.
    #[arg(long)]
    pub evidence: Option<PathBuf>,
}

/// A priority as a person writes it.
fn parse_priority(text: &str) -> Result<Priority, String> {
    let number = text
        .parse::<u8>()
        .map_err(|_| "a priority is a number from 0 to 4".to_owned())?;
    Priority::new(number).map_err(|error| error.to_string())
}

/// How far another item's work gets, checked and kept as written.
fn parse_reaches(text: &str) -> Result<String, String> {
    Reaches::parse(text)
        .map(|_| text.to_owned())
        .map_err(|error| error.to_string())
}

/// A value given for a field that may have none: `none` takes the field's value away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrNone<T>(pub Option<T>);

/// A severity, or `none` for no severity.
fn parse_severity(text: &str) -> Result<OrNone<Severity>, String> {
    if text == "none" {
        return Ok(OrNone(None));
    }
    Severity::parse(text)
        .map(|severity| OrNone(Some(severity)))
        .map_err(|error| error.to_string())
}

/// A name of a list, or `none` for no value.
fn parse_listed(text: &str) -> Result<OrNone<String>, String> {
    Ok(OrNone((text != "none").then(|| text.to_owned())))
}

/// An item, or `none` for no item.
fn parse_parent(text: &str) -> Result<OrNone<ItemKey>, String> {
    if text == "none" {
        return Ok(OrNone(None));
    }
    ItemKey::parse(text)
        .map(|key| OrNone(Some(key)))
        .map_err(|error| error.to_string())
}

/// A commit of a repository, `<repo>@<sha>`.
fn parse_repo_commit(text: &str) -> Result<(RepoId, CommitSha), String> {
    let (repo, commit) = text
        .split_once('@')
        .ok_or_else(|| "name the commit as <repo>@<sha>".to_owned())?;
    Ok((
        RepoId::parse(repo).map_err(|error| error.to_string())?,
        CommitSha::parse(commit).map_err(|error| error.to_string())?,
    ))
}

/// `yw new`.
#[derive(Debug, Args)]
pub struct NewArgs {
    /// The title; with `--title`, the reference in the outside tracker, `scheme:value`
    /// (`gh:acme/api#42`).
    pub first: String,
    /// The title, when the first argument is the reference.
    #[arg(long, value_parser = Title::parse)]
    pub title: Option<Title>,
    /// The reference in the outside tracker, `scheme:value`; an item without one is local.
    #[arg(long = "ref", value_parser = ExternalRef::parse, conflicts_with = "title")]
    pub reference: Option<ExternalRef>,
    /// What the item is about, in a few sentences.
    #[arg(long)]
    pub summary: Option<String>,
    /// The severity, S1 to S4.
    #[arg(long, value_parser = Severity::parse)]
    pub severity: Option<Severity>,
    /// The module, one the project's settings list.
    #[arg(long)]
    pub module: Option<String>,
    /// The environment, one the project's settings list.
    #[arg(long)]
    pub environment: Option<String>,
    /// The work type, one the project's settings list.
    #[arg(long)]
    pub work_type: Option<String>,
    /// The priority: 0 to 4, lower is sooner.
    #[arg(long, value_parser = parse_priority)]
    pub priority: Option<Priority>,
    /// The repository it belongs to, one the project lists: its id (`api`) or its remote's path
    /// (`acme/api`).
    #[arg(long)]
    pub repo: Option<String>,
    /// The item it is part of.
    #[arg(long, value_parser = ItemKey::parse)]
    pub parent: Option<ItemKey>,
    /// Publish it in the tracker at once.
    #[arg(long)]
    pub publish: bool,
    /// An open item that is the same work: nothing is created, and that item is shown.
    #[arg(long, value_parser = ItemKey::parse)]
    pub same: Vec<ItemKey>,
    /// An open item this work follows from.
    #[arg(long, value_parser = ItemKey::parse)]
    pub follow_up: Vec<ItemKey>,
    /// An open item this work is related to.
    #[arg(long, value_parser = ItemKey::parse)]
    pub sibling: Vec<ItemKey>,
    /// An open item that is the same work in another repository.
    #[arg(long, value_parser = ItemKey::parse)]
    pub twin: Vec<ItemKey>,
    /// An open item that looks alike and is other work; yw does not ask about it again.
    #[arg(long, value_parser = ItemKey::parse)]
    pub differs: Vec<ItemKey>,
}

impl NewArgs {
    /// The reference and the title: the first argument is the reference when `--title` is
    /// given, and the title otherwise.
    ///
    /// # Errors
    /// The sentence saying which argument is not valid.
    pub fn named(&self) -> Result<(Option<ExternalRef>, Title), String> {
        match &self.title {
            Some(title) => {
                let reference = ExternalRef::parse(&self.first).map_err(|error| {
                    format!("with --title, the first argument is the reference: {error}")
                })?;
                Ok((Some(reference), title.clone()))
            }
            None => {
                let title = Title::parse(&self.first)
                    .map_err(|error| format!("the title is not valid: {error}"))?;
                Ok((self.reference.clone(), title))
            }
        }
    }

    /// Every answer given, each with the open item it is about.
    pub fn answers(&self) -> Vec<(SimilarAnswer, &ItemKey)> {
        [
            (SimilarAnswer::Same, &self.same),
            (SimilarAnswer::FollowUp, &self.follow_up),
            (SimilarAnswer::Sibling, &self.sibling),
            (SimilarAnswer::Twin, &self.twin),
            (SimilarAnswer::Differs, &self.differs),
        ]
        .into_iter()
        .flat_map(|(answer, keys)| keys.iter().map(move |key| (answer, key)))
        .collect()
    }
}

/// `yw search`.
#[derive(Debug, Args)]
pub struct SearchArgs {
    /// The words to look for.
    pub phrase: String,
    /// How many items to show, 1 to 10.
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=10))]
    pub limit: Option<u8>,
}

/// A work item named by its local id or its reference.
#[derive(Debug, Args)]
pub struct KeyArgs {
    /// The item: its local id (`12`) or its reference (`gh:acme/api#42`).
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
}

/// `yw run`.
#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
pub struct RunArgs {
    /// What to do with runs on this machine, in place of starting one.
    #[command(subcommand)]
    pub action: Option<RunAction>,
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse, required = true)]
    pub key: Option<ItemKey>,
    /// An area the work will change, beside the ones the item names: `repo:area`, or a name one
    /// repository declares. Repeat it for several.
    #[arg(long = "area")]
    pub areas: Vec<String>,
    /// Another item you already hold that this pull request will deliver. Repeat for several.
    #[arg(long = "related", value_parser = ItemKey::parse)]
    pub related: Vec<ItemKey>,
    /// The branch to work from and to propose the work to, in place of the one the run settings
    /// name. It is a branch of the same remote.
    #[arg(long, value_parser = BranchName::parse)]
    pub base: Option<BranchName>,
    /// The profile whose agents do the work, in place of those the run settings name for every run:
    /// a name under `run.profiles` in them. `yw run preflight` lists them.
    #[arg(long, value_parser = ProfileName::parse)]
    pub profile: Option<ProfileName>,
    /// The pipeline the run follows, whatever the run settings and the labels of the issue say. `yw run
    /// pipelines` lists them.
    #[arg(long, value_parser = PipelineName::parse)]
    pub pipeline: Option<PipelineName>,
    /// Stay running and continue when you answer the agent in the web interface.
    #[arg(long)]
    pub wait_for_answers: bool,
    /// The order this run carries out, as `yw run listen` wrote it down.
    #[arg(long, hide = true, conflicts_with_all = ["related", "wait_for_answers"])]
    pub order: Option<PathBuf>,
}

/// What `yw run` does with runs on this machine.
#[derive(Debug, Subcommand)]
pub enum RunAction {
    /// Inspect local run settings and prerequisites without starting a run.
    Preflight,
    /// List the pipelines a run in this checkout can follow, and which of them the run settings lead
    /// to. A description that cannot be used is listed with the reason.
    Pipelines,
    /// List the runs, and settle the ones whose pull request was merged or closed.
    Status,
    /// Start, stop and resume runs in this checkout as you ask in the browser, until Ctrl-C. A run
    /// goes on when you answer its question there, and when the listening ends.
    Listen {
        /// How many runs of this project may be at work on this machine at once, those started in a
        /// terminal included. What is asked beyond that waits.
        #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u32).range(1..=16))]
        at_once: u32,
    },
    /// Verify and queue opted-in issue labels for a run's recorded pull request.
    Reconcile {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
    },
    /// Go on with a run that stopped before it was done, where it stopped.
    Resume {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// The order this carries out, as `yw run listen` wrote it down.
        #[arg(long, hide = true)]
        order: Option<PathBuf>,
    },
    /// Merge what the base got meanwhile into the branch of a run whose pull request waits for you.
    /// Its agent settles the conflicts, and the checks and the review run again.
    BringInBase {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// The order this carries out, as `yw run listen` wrote it down.
        #[arg(long, hide = true)]
        order: Option<PathBuf>,
    },
    /// Stop an agent or check. Save edits before stopping if the tree is still being assigned.
    /// Only claims the run can prove it acquired are released. Check the item afterward.
    Stop {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// The order this carries out, as `yw run listen` wrote it down.
        #[arg(long, hide = true)]
        order: Option<PathBuf>,
    },
    /// Show why and what a run changed, what it did, step by step, and what its programs printed.
    Log {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// Print the output of this number, as its program printed it.
        #[arg(long, value_name = "NUMBER", value_parser = output_number)]
        output: Option<OutputNumber>,
    },
    /// Print where the work of a run can be looked at and tried. When the run has no worktree of its
    /// own now, one is opened for you at the commit of its work, and prepared as your run settings
    /// say.
    Tree {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// Remove the worktree that was opened for you. One with changes stays.
        #[arg(long)]
        close: bool,
        /// Remove it only when nothing more happens in the run, as `yw run listen` does.
        #[arg(long, hide = true, requires = "close")]
        once_over: bool,
        /// Wait for as long as another process has the worktree in hand, as `yw run listen` does.
        #[arg(long, hide = true)]
        in_turn: bool,
    },
    /// Wait for web answers to this run's questions and continue on this machine.
    Watch {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// Take the answer that is there and wait for no other, as `yw run listen` does.
        #[arg(long, hide = true)]
        once: bool,
    },
    /// Answer what a run's agent asked, and go on with the run.
    Answer {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// The answer, in your own words; `-` reads it from standard input.
        answer: String,
    },
    /// Tell a run's agent something while it works. It hears it between two pieces of its work, on
    /// whichever of your machines that is.
    Tell {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// What to tell it; `-` reads it from standard input.
        #[arg(required_unless_present = "take_back")]
        words: Option<String>,
        /// Say it in place of what you said before and the run has not heard.
        #[arg(long)]
        instead: bool,
        /// Take back what you said before and the run has not heard.
        #[arg(long, conflicts_with_all = ["words", "instead"])]
        take_back: bool,
    },
}

/// `yw claim`.
#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
pub struct ClaimArgs {
    /// What to do with a claim you hold, in place of claiming.
    #[command(subcommand)]
    pub action: Option<ClaimAction>,
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse, required = true)]
    pub key: Option<ItemKey>,
    /// An area you will change: `repo:area`, or a name one repository declares. Repeat it for
    /// several.
    #[arg(long = "area")]
    pub areas: Vec<String>,
    /// Make the claim wide over these areas, comma-separated, for a change that cuts across them:
    /// it holds none of them, and each member holding one is asked to acknowledge, which lets you
    /// edit there. Needs `--reason`.
    #[arg(long = "wide", value_delimiter = ',', requires = "reason")]
    pub wide: Vec<String>,
    /// Why the wide change is made, as the members it asks read it.
    #[arg(long, requires = "wide")]
    pub reason: Option<String>,
    /// The work is debt only — refactoring, clean-up — not a feature: a feature claim that needs
    /// one of its areas takes it, after you hand it over. Applies to a new claim; a renewal keeps
    /// the kind the claim has.
    #[arg(long)]
    pub debt: bool,
    /// The branch your work is on, `[<repo>:]<branch>`: the repository by its id or its remote's
    /// path, this checkout's repository when left out. It is what the overlap radar measures for
    /// the claim, until a pull request's head or the branch of a worktree held for the item
    /// replaces it. Repeat it for a branch in each of several repositories.
    #[arg(long = "branch", value_parser = NamedBranch::parse)]
    pub branches: Vec<NamedBranch>,
}

/// What `yw claim` does with a claim the member holds.
#[derive(Debug, Subcommand)]
pub enum ClaimAction {
    /// Record a pull request of your claim: the claim waits in review and never goes stale while
    /// the pull request is open. It keeps its areas, so nobody edits the files under review, unless
    /// its tracker moves the item into a state the project hands work on at, or an area your work
    /// has not touched for the project's idle period is given back. Its merge completes the claim,
    /// unless `--more` says more pull requests of the item follow. Record a pull request that
    /// delivers several items on each of them, one call for each: its merge completes only the
    /// items it is recorded on.
    Review(ReviewArgs),
    /// Give areas of your claim up. An area another member's feature claim waits for moves to it
    /// at once: commit and push what you have there first, and list the files you hand over in
    /// the conversation that asked for it.
    Narrow(NarrowArgs),
}

/// `yw claim narrow`.
#[derive(Debug, Args)]
pub struct NarrowArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// An area to give up: `repo:area`, or a name one repository declares. Repeat it for several.
    #[arg(long = "area", required = true)]
    pub areas: Vec<String>,
}

/// `yw claim review`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("which").required(true).args(["pr", "drop_pr"])))]
pub struct ReviewArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The pull request to record, `<owner>/<repo>#<number>`.
    #[arg(long, value_parser = PrRef::parse)]
    pub pr: Option<PrRef>,
    /// More pull requests of the item follow this one: its merge returns the claim to work
    /// rather than completing it.
    #[arg(long, requires = "pr")]
    pub more: bool,
    /// The pull request's head branch (`bob/42-refunds` or `refs/heads/bob/42-refunds`): the
    /// claim's branch in the pull request's repository from then on. Without it, the claim takes the
    /// head another claim of yours learned from the pull request, or else the one yw read from the
    /// tracker while the pull request is open, if any.
    #[arg(long, requires = "pr", value_parser = BranchName::parse_ref)]
    pub head: Option<BranchName>,
    /// Remove a pull request you recorded by mistake; with none left, the claim is worked on
    /// again. Your other claims that record it keep it.
    #[arg(long, value_parser = PrRef::parse, conflicts_with = "pr")]
    pub drop_pr: Option<PrRef>,
}

/// `yw dep`.
#[derive(Debug, Subcommand)]
pub enum DepCommand {
    /// Record that the item is blocked by another; an import never removes this edge.
    Add(DepArgs),
    /// Remove that the item is blocked by another.
    Rm(DepArgs),
}

/// `yw dep add` and `yw dep rm`.
#[derive(Debug, Args)]
pub struct DepArgs {
    /// The item that waits: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The item it waits for: its local id or its reference.
    #[arg(long = "blocked-by", value_parser = ItemKey::parse)]
    pub blocked_by: ItemKey,
}

/// `yw takeover`.
#[derive(Debug, Args)]
pub struct TakeoverArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// Why, sent to the member who held it. Leave it out, with a yw server from 0.1.11 on, and
    /// yw tells them how long their claim showed no sign of work.
    #[arg(long)]
    pub reason: Option<String>,
    /// An area you will change. Repeat it for several.
    #[arg(long = "area")]
    pub areas: Vec<String>,
    /// Make the new claim debt work; without it, the claim keeps the kind the stale one had.
    #[arg(long)]
    pub debt: bool,
    /// Make the new claim a feature; without it, the claim keeps the kind the stale one had.
    #[arg(long, conflicts_with = "debt")]
    pub feature: bool,
}

/// `yw check`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("what").required(true).args(["paths", "git_range", "push"])))]
pub struct CheckArgs {
    /// The paths you are about to change, relative to the current directory or absolute.
    pub paths: Vec<PathBuf>,
    /// Warn about every path the commits of this range change (`origin/main..HEAD`), merge
    /// commits left out. Warnings only: the command always succeeds.
    #[arg(long, value_name = "REV-RANGE", conflicts_with = "paths")]
    pub git_range: Option<String>,
    /// With `--git-range`, only the commits of this author; `me` is the author git is set up as.
    #[arg(long, requires = "git_range", conflicts_with = "paths")]
    pub author: Option<String>,
    /// Check the push git describes on standard input, as its pre-push hook receives it
    /// (`<local ref> <local sha> <remote ref> <remote sha>` per line), with the hook's arguments
    /// as `--remote "$1" --url "$2"`: refused for a protected branch of the repository pushed to
    /// that you are not among the pushers of — judged from what this machine remembers, even when
    /// the server cannot be reached — and while a slot another member holds freezes a ref it
    /// pushes to; silent otherwise. Anything else that keeps it from deciding lets the push go
    /// with one warning.
    #[arg(long, conflicts_with_all = ["paths", "git_range"])]
    pub push: bool,
    /// With `--push`, the remote pushed to: its name, or the URL when the push named none (the
    /// pre-push hook's first argument). Without it, the push is judged as one to the repository
    /// the checkout governs.
    #[arg(long, requires = "push")]
    pub remote: Option<String>,
    /// With `--push`, the URL pushed to (the pre-push hook's second argument).
    #[arg(long, requires = "push")]
    pub url: Option<String>,
}

/// `yw grant`.
#[derive(Debug, Args)]
pub struct GrantArgs {
    /// The grantee's work item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The area you hold.
    #[arg(long)]
    pub area: String,
    /// The member who may edit in it.
    #[arg(long, value_parser = Handle::parse)]
    pub to: Handle,
}

/// `yw ask-grant`.
#[derive(Debug, Args)]
pub struct AskGrantArgs {
    /// Your work item, the one that needs the edit: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The area you need to edit in.
    #[arg(long)]
    pub area: String,
}

/// `yw revoke-grant`.
#[derive(Debug, Args)]
pub struct RevokeGrantArgs {
    /// The grant's id.
    #[arg(value_parser = parse_grant)]
    pub id: GrantId,
}

fn parse_grant(text: &str) -> Result<GrantId, String> {
    text.parse::<u64>()
        .ok()
        .filter(|number| *number > 0)
        .map(GrantId)
        .ok_or_else(|| format!("'{text}' is not a grant id; ids are whole numbers"))
}

/// `yw send`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("recipients").required(true).args(["to", "project"])))]
pub struct SendArgs {
    /// A member to send it to. Repeat it for several.
    #[arg(long, value_parser = Handle::parse)]
    pub to: Vec<Handle>,
    /// Send it to every person in the project.
    #[arg(long)]
    pub project: bool,
    /// The subject.
    #[arg(long, value_parser = Subject::parse)]
    pub subject: Subject,
    /// The work item it is about: its local id or its reference.
    #[arg(long, value_parser = ItemKey::parse)]
    pub item: Option<ItemKey>,
    /// How much it asks for its recipients' attention: normal, high or urgent.
    #[arg(long, value_parser = Importance::parse, default_value = "normal")]
    pub importance: Importance,
    /// Ask each recipient to acknowledge it.
    #[arg(long)]
    pub ack: bool,
    /// The message; `-` reads it from standard input.
    pub body: String,
}

/// `yw inbox`.
#[derive(Debug, Args)]
pub struct InboxArgs {
    /// Only the conversations with messages you have not read.
    #[arg(long)]
    pub unread: bool,
    /// Also list the messages that ask you for an acknowledgement you have not given.
    #[arg(long)]
    pub unacked: bool,
}

/// `yw ack`.
#[derive(Debug, Args)]
pub struct AckArgs {
    /// The message's id, as `yw thread` and `yw inbox --unacked` show it.
    #[arg(value_parser = parse_message)]
    pub id: MessageId,
}

fn parse_message(text: &str) -> Result<MessageId, String> {
    text.parse::<u64>()
        .ok()
        .filter(|number| *number > 0)
        .map(MessageId)
        .ok_or_else(|| format!("'{text}' is not a message id; ids are whole numbers"))
}

/// `yw feedback`.
#[derive(Debug, Subcommand)]
pub enum FeedbackCommand {
    /// A refusal that was wrong, by the id its reason ends with (`r-7f3a`).
    FalseRefusal(FalseRefusalArgs),
    /// A file whose conflict you resolved by hand while rebasing; only the area it lies in is
    /// kept.
    Conflict(ConflictArgs),
}

/// `yw feedback false-refusal`.
#[derive(Debug, Args)]
pub struct FalseRefusalArgs {
    /// The refusal's id, as its reason shows it.
    #[arg(value_parser = RefusalId::parse)]
    pub id: RefusalId,
    /// Why it was wrong, one line of at most 280 characters (`-` reads it from standard input).
    /// It is kept as written for 90 days and read by you and the project's admins: name no path,
    /// command line, credential or customer's data.
    #[arg(long)]
    pub reason: String,
}

/// `yw feedback conflict`.
#[derive(Debug, Args)]
pub struct ConflictArgs {
    /// The file, relative to the current directory or absolute.
    pub path: PathBuf,
    /// What conflicted, one line of at most 280 characters (`-` reads it from standard input). It
    /// is kept as written for 90 days and read by you and the project's admins: name no path,
    /// command line, credential or customer's data.
    #[arg(long)]
    pub reason: String,
}

/// `yw escalate`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("subject").required(true).args(["item", "slot", "thread"])))]
pub struct EscalateArgs {
    /// The work item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub item: Option<ItemKey>,
    /// The slot instead (`deploy:prod`).
    #[arg(long, value_parser = SlotName::parse)]
    pub slot: Option<SlotName>,
    /// The conversation instead, by its id.
    #[arg(long, value_parser = parse_thread)]
    pub thread: Option<ThreadId>,
    /// Why, as the arbiters read it: what each side wants, and what has been tried.
    #[arg(long, value_parser = EscalationReason::parse)]
    pub reason: EscalationReason,
}

/// `yw notify`: without a subcommand, lists the channels.
#[derive(Debug, Args)]
pub struct NotifyArgs {
    /// What to do with the channels.
    #[command(subcommand)]
    pub command: Option<NotifyCommand>,
}

/// `yw notify <subcommand>`.
#[derive(Debug, Subcommand)]
pub enum NotifyCommand {
    /// Tell you in Slack: yw sends a code to your Slack member id, which you confirm with
    /// `yw notify confirm`.
    Slack(NotifySlackArgs),
    /// Tell you in Telegram: yw gives a code, which you send to its bot as `/start <code>`.
    Telegram,
    /// Tell you by email: yw sends a code to the address, which you confirm with
    /// `yw notify confirm`.
    Email(NotifyEmailArgs),
    /// Confirm the channel yw sent a code to, with that code.
    Confirm(NotifyConfirmArgs),
    /// Remove a channel; nothing more is sent there.
    Off(NotifyOffArgs),
}

/// `yw notify slack`.
#[derive(Debug, Args)]
pub struct NotifySlackArgs {
    /// Your Slack member id (`U0ALICE01`), from your Slack profile.
    pub member: String,
}

/// `yw notify email`.
#[derive(Debug, Args)]
pub struct NotifyEmailArgs {
    /// The address to tell you at.
    pub address: String,
}

/// `yw notify confirm`.
#[derive(Debug, Args)]
pub struct NotifyConfirmArgs {
    /// The code yw sent to the channel.
    pub code: String,
}

/// `yw notify off`.
#[derive(Debug, Args)]
pub struct NotifyOffArgs {
    /// The channel to remove: `slack`, `telegram` or `email`.
    #[arg(value_parser = ChannelKind::parse)]
    pub kind: ChannelKind,
}

/// `yw read`: one conversation, everything yw wrote, or everything about a work item.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("which").required(true).args(["id", "yw", "item"])))]
pub struct ReadArgs {
    /// The conversation's id.
    #[arg(value_parser = parse_thread)]
    pub id: Option<ThreadId>,
    /// Every message yw wrote that you may read, in every conversation, instead.
    #[arg(long, alias = "dibs")]
    pub yw: bool,
    /// Every message of every conversation about this work item that you may read, instead: its
    /// local id or its reference.
    #[arg(long, value_parser = ItemKey::parse)]
    pub item: Option<ItemKey>,
}

/// A conversation named by its id.
#[derive(Debug, Args)]
pub struct ThreadArgs {
    /// The conversation's id.
    #[arg(value_parser = parse_thread)]
    pub id: ThreadId,
}

fn parse_thread(text: &str) -> Result<ThreadId, String> {
    text.parse::<u64>()
        .ok()
        .filter(|number| *number > 0)
        .map(ThreadId)
        .ok_or_else(|| format!("'{text}' is not a conversation id; ids are whole numbers"))
}

/// `yw admin`.
#[derive(Debug, Subcommand)]
pub enum AdminCommand {
    /// Manage members.
    #[command(subcommand)]
    Member(MemberCommand),
    /// Manage tokens.
    #[command(subcommand)]
    Token(TokenCommand),
    /// Manage the project's settings.
    #[command(subcommand)]
    Settings(SettingsCommand),
    /// End any member's claim on an item.
    ForceRelease(KeyArgs),
    /// Manage slots.
    #[command(subcommand)]
    Slot(AdminSlotCommand),
    /// Manage conversations.
    #[command(subcommand)]
    Thread(AdminThreadCommand),
}

/// `yw admin thread`.
#[derive(Debug, Subcommand)]
pub enum AdminThreadCommand {
    /// Delete a conversation and every message in it at once; the log keeps only that it was
    /// deleted.
    Delete(ThreadArgs),
}

/// `yw admin slot`.
#[derive(Debug, Subcommand)]
pub enum AdminSlotCommand {
    /// End any member's hold on a slot, telling them why; the first waiter is offered it.
    ForceRelease(SlotReasonArgs),
}

/// A slot and the reason given for acting on it.
#[derive(Debug, Args)]
pub struct SlotReasonArgs {
    /// The slot (`deploy:prod`).
    #[arg(value_parser = SlotName::parse)]
    pub slot: SlotName,
    /// Why, sent to the member who holds it.
    #[arg(long)]
    pub reason: String,
}

/// The longest `--wait`: under the time an agent's shell tool lets a command run.
pub const MAX_WAIT: Duration = Duration::from_secs(9 * 60);

/// The longest `yw worktree take --wait`: under the time an agent host lets a hook run.
pub const MAX_WORKTREE_WAIT: Duration = Duration::from_secs(14 * 60);

/// `yw worktree`.
#[derive(Debug, Subcommand)]
pub enum WorktreeCommand {
    /// Take a worktree of the pool for an agent, rescue the work it held onto a branch, reset it
    /// (or prepare it) and print its path as the last line. Without --agent a fresh agent key is
    /// made, so every take is a holder of its own. Exits 1 when every worktree is held.
    Take(WorktreeTakeArgs),
    /// Release a worktree: by its name, by its agent, or the one the current directory lies in.
    Release(WorktreeReleaseArgs),
    /// Show each worktree of the pool: prepared or not, who holds it and since when, whether it is
    /// set aside as broken, and the rescue branches made from it.
    List,
    /// Prepare a worktree, or all of them, with the project's prepare command, and take a worktree
    /// set aside as broken back into the pool when it succeeds.
    Prepare(WorktreePrepareArgs),
    /// Leave a sign of life in a worktree for its holder, as a tool run in it would: for a person
    /// or a script working in it from outside it, so that its hold does not end for silence.
    Beat(WorktreeBeatArgs),
    /// Keep the pool, as a schedule does every few minutes: send the signs of life left in its
    /// worktrees, and stop the environment of each worktree free longer than idle_after with the
    /// project's idle command. Does nothing in a checkout without a pool.
    Upkeep,
}

/// `yw worktree take`.
#[derive(Debug, Args)]
pub struct WorktreeTakeArgs {
    /// Why you take it, as every member reads it under Worktrees held on the pages.
    #[arg(long, value_parser = Purpose::parse)]
    pub purpose: Option<Purpose>,
    /// The work item it is for: its local id or its reference.
    #[arg(long, value_parser = ItemKey::parse)]
    pub item: Option<ItemKey>,
    /// The agent the worktree is for, as its host names it; the same agent taking again gets the
    /// same worktree, untouched.
    #[arg(long, value_parser = AgentKey::parse)]
    pub agent: Option<AgentKey>,
    /// When every worktree is held, wait this long (at most 14m) for one to be released.
    #[arg(long, value_parser = worktree_wait)]
    pub wait: Option<Duration>,
    /// Finish the whole take within this time: wait only as long as leaves a reset its time, and
    /// never prepare a worktree, starting its preparation in the background instead.
    #[arg(long, value_parser = interval)]
    pub deadline: Option<Duration>,
    /// How often a waiting take asks again.
    #[arg(long, hide = true, value_parser = interval, default_value = "5s")]
    pub poll_every: Duration,
}

/// `yw worktree release`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("which").args(["worktree", "agent"])))]
pub struct WorktreeReleaseArgs {
    /// The worktree (`worktree2`); the one the current directory lies in when no worktree and no
    /// agent is named.
    #[arg(value_parser = WorktreeName::parse)]
    pub worktree: Option<WorktreeName>,
    /// The agent whose worktree to release, as its take named or printed it.
    #[arg(long, value_parser = AgentKey::parse)]
    pub agent: Option<AgentKey>,
}

/// `yw worktree beat`.
#[derive(Debug, Args)]
pub struct WorktreeBeatArgs {
    /// The worktree (`worktree2`).
    #[arg(value_parser = WorktreeName::parse)]
    pub worktree: WorktreeName,
}

/// `yw worktree prepare`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("which").required(true).args(["worktree", "all"])))]
pub struct WorktreePrepareArgs {
    /// The worktree (`worktree2`).
    #[arg(value_parser = WorktreeName::parse)]
    pub worktree: Option<WorktreeName>,
    /// Every worktree of the pool.
    #[arg(long)]
    pub all: bool,
}

fn worktree_wait(text: &str) -> Result<Duration, String> {
    let wait = interval(text)?;
    if wait > MAX_WORKTREE_WAIT {
        return Err("wait at most 14m, under the time a hook may run".to_owned());
    }
    Ok(wait)
}

/// `yw tracker`.
#[derive(Debug, Subcommand)]
pub enum TrackerCommand {
    /// Your GitHub token, which yw acts on GitHub with in your name.
    #[command(subcommand)]
    Token(TrackerTokenCommand),
    /// Show where the project's writes to GitHub stand: how many wait, run, are done or need a
    /// person, the tokens GitHub asked yw to slow down for, when the last passes ended, what they
    /// could not read, how far the forge has read each repository's pull requests, and the
    /// blocked and failed writes with their ids and reasons.
    Status,
    /// File a comment on an issue or a pull request, posted in your name. The same --key posts it
    /// once however often you file it, so a command run again after a lost answer is safe.
    Comment(TrackerCommentArgs),
    /// Queue a blocked or failed write again, with every attempt back: one of your own, or, as an
    /// admin, anyone's. One blocked because its author left the project is written with your
    /// token from then on. Issue label attestations cannot be transferred.
    Retry(TrackerActionArgs),
    /// Drop a write that has not been made, so it never is: one of your own, or, as an admin,
    /// anyone's.
    Cancel(TrackerActionArgs),
}

/// `yw tracker comment`.
#[derive(Debug, Args)]
pub struct TrackerCommentArgs {
    /// The repository, `owner/name`, as the tracker settings list it.
    #[arg(long)]
    pub repo: String,
    /// The issue's or pull request's number.
    #[arg(long)]
    pub number: u64,
    /// The key the comment is filed under: up to 100 letters, digits and `._:/#-`.
    #[arg(long)]
    pub key: String,
    /// The file holding the comment, or `-` to read it from standard input.
    #[arg(long, value_name = "FILE")]
    pub body_file: PathBuf,
}

/// `yw tracker retry` and `yw tracker cancel`.
#[derive(Debug, Args)]
pub struct TrackerActionArgs {
    /// The write's id, as `yw tracker status` lists it.
    pub id: u64,
}

/// `yw tracker token`.
#[derive(Debug, Subcommand)]
pub enum TrackerTokenCommand {
    /// Store your GitHub token: pasted at the prompt (not shown), piped in on standard input, or
    /// with --from-gh taken from `gh auth token`. Never give it as an argument. GitHub is asked
    /// whose it is first; it needs the repo and project scopes.
    Set(TrackerTokenSetArgs),
    /// Delete your GitHub token for this project from this yw server, which finishes the call or
    /// the reading it has already begun and then does nothing on GitHub in your name for the project
    /// unless you store one again.
    Clear,
    /// Show whose your stored token is, its scopes, and whether yw can use it.
    Status(TrackerTokenStatusArgs),
}

/// `yw tracker token set`.
#[derive(Debug, Args)]
pub struct TrackerTokenSetArgs {
    /// Take the token gh is signed in with (`gh auth token`) instead of reading it.
    #[arg(long)]
    pub from_gh: bool,
}

/// `yw tracker token status`.
#[derive(Debug, Args)]
pub struct TrackerTokenStatusArgs {
    /// Show every member's token instead of yours (admins only).
    #[arg(long)]
    pub all: bool,
}

/// `yw slot`.
#[derive(Debug, Subcommand)]
pub enum SlotCommand {
    /// Take a slot, renew your hold, or join its queue; with --wait, wait for it to be offered
    /// to you. Exits 0 when you hold it, 1 when you are still queued.
    Take(SlotTakeArgs),
    /// Take the slot (or wait for it with --wait), run the command while holding it with a
    /// heartbeat every 30 seconds, and release it when the command ends, with its exit status.
    Run(SlotRunArgs),
    /// Release a slot you hold; the first member waiting is offered it.
    Release(SlotArgs),
    /// Leave a slot's queue, or give up the offer to you.
    Leave(SlotArgs),
    /// Show every slot: who holds it and why, until when, and who waits.
    List,
    /// Show what a command line needs according to a settings file, without asking a server.
    Test(SlotTestArgs),
    /// Take over another member's stalled hold, telling them what you checked.
    Takeover(SlotTakeoverArgs),
}

/// A slot named on the command line.
#[derive(Debug, Args)]
pub struct SlotArgs {
    /// The slot (`deploy:prod`).
    #[arg(value_parser = SlotName::parse)]
    pub slot: SlotName,
}

/// What a take asks for.
#[derive(Debug, Args)]
pub struct SlotAsk {
    /// The slot (`deploy:prod`).
    #[arg(value_parser = SlotName::parse)]
    pub slot: SlotName,
    /// Why you take it, as every member reads it; never a credential, a host or a customer's
    /// data.
    #[arg(long, value_parser = Purpose::parse)]
    pub purpose: Purpose,
    /// The work item it is for: its local id or its reference.
    #[arg(long, value_parser = ItemKey::parse)]
    pub item: Option<ItemKey>,
    /// When the slot is held, wait this long (at most 9m) for it to be offered to you.
    #[arg(long, value_parser = wait_duration)]
    pub wait: Option<Duration>,
    /// How often a waiting take asks again.
    #[arg(long, hide = true, value_parser = interval, default_value = "10s")]
    pub poll_every: Duration,
}

/// `yw slot take`.
#[derive(Debug, Args)]
pub struct SlotTakeArgs {
    /// The slot and why.
    #[command(flatten)]
    pub ask: SlotAsk,
    /// Hold it until this forge workflow's run for this commit finishes (`deploy.yml@<sha>`),
    /// whatever this machine does meanwhile.
    #[arg(long, value_name = "WORKFLOW@SHA")]
    pub until_run: Option<String>,
}

/// `yw slot run`.
#[derive(Debug, Args)]
pub struct SlotRunArgs {
    /// The slot and why.
    #[command(flatten)]
    pub ask: SlotAsk,
    /// How often the run sends its heartbeat.
    #[arg(long, hide = true, value_parser = interval, default_value = "30s")]
    pub heartbeat_every: Duration,
    /// The command and its arguments, after `--`.
    #[arg(last = true, required = true, num_args = 1..)]
    pub command: Vec<OsString>,
}

/// `yw slot takeover`.
#[derive(Debug, Args)]
pub struct SlotTakeoverArgs {
    /// The slot (`deploy:prod`).
    #[arg(value_parser = SlotName::parse)]
    pub slot: SlotName,
    /// What you checked before taking it over, sent to the member whose hold stalled.
    #[arg(long)]
    pub reason: String,
    /// Why you hold it now.
    #[arg(long, value_parser = Purpose::parse)]
    pub purpose: Purpose,
}

/// `yw slot test`.
#[derive(Debug, Args)]
pub struct SlotTestArgs {
    /// The settings file (TOML), as `yw admin settings apply` takes it.
    pub settings: PathBuf,
    /// The repository the command runs in, for a project that lists several.
    #[arg(long, value_parser = RepoId::parse)]
    pub repo: Option<RepoId>,
    /// The command line, after `--`; several words are joined by spaces.
    #[arg(last = true, required = true, num_args = 1..)]
    pub line: Vec<String>,
}

fn wait_duration(text: &str) -> Result<Duration, String> {
    let wait = interval(text)?;
    if wait > MAX_WAIT {
        return Err("wait at most 9m, under the time a shell tool lets a command run".to_owned());
    }
    Ok(wait)
}

fn interval(text: &str) -> Result<Duration, String> {
    let parsed = parse_duration(text).map_err(|error| error.to_string())?;
    let seconds = u64::try_from(parsed.whole_seconds()).map_err(|_| "a duration is positive")?;
    if seconds == 0 {
        return Err("a duration is longer than 0s".to_owned());
    }
    Ok(Duration::from_secs(seconds))
}

/// `yw admin member`.
#[derive(Debug, Subcommand)]
pub enum MemberCommand {
    /// Add a member and print their first token, once.
    Add(MemberAddArgs),
    /// Remove a member: revoke their tokens, end their browser sessions, release their claims and
    /// slots and take them out of slot queues. Their messages stay.
    Remove(HandleArgs),
}

/// `yw admin member add`.
#[derive(Debug, Args)]
pub struct MemberAddArgs {
    /// Their handle.
    #[arg(value_parser = Handle::parse)]
    pub handle: Handle,
    /// The name shown for them.
    #[arg(long, value_parser = DisplayName::parse)]
    pub name: DisplayName,
    /// Their login in the outside tracker, such as their GitHub login.
    #[arg(long, visible_alias = "github", value_parser = ExternalLogin::parse)]
    pub login: Option<ExternalLogin>,
    /// Their role.
    #[arg(long, value_enum, default_value = "member")]
    pub role: RoleArg,
}

/// The role a new member gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum RoleArg {
    /// A person who also manages the project.
    Admin,
    /// A person working in the project.
    Member,
    /// An integration that feeds the project's items from an outside tracker; it holds no claim
    /// and reads no conversation.
    Importer,
}

impl From<RoleArg> for Role {
    fn from(value: RoleArg) -> Self {
        match value {
            RoleArg::Admin => Self::Admin,
            RoleArg::Member => Self::Member,
            RoleArg::Importer => Self::Importer,
        }
    }
}

/// `yw admin token`.
#[derive(Debug, Subcommand)]
pub enum TokenCommand {
    /// Revoke every token of a member and print a new one, once.
    Rotate(HandleArgs),
}

/// A member named by their handle.
#[derive(Debug, Args)]
pub struct HandleArgs {
    /// Their handle.
    #[arg(value_parser = Handle::parse)]
    pub handle: Handle,
}

/// `yw admin settings`.
#[derive(Debug, Subcommand)]
pub enum SettingsCommand {
    /// Make a settings file the project's settings.
    Apply(FileArgs),
}

/// A file to read.
#[derive(Debug, Args)]
pub struct FileArgs {
    /// The settings file (TOML).
    pub file: PathBuf,
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_command_but_the_sync_the_tool_server_and_self_update_reports_after_it_ran() {
        let reports = |line: &[&str], off: bool| {
            let Invocation::Service(command) = Cli::try_parse_from(line).unwrap().command else {
                panic!("{line:?} is no command of the server");
            };
            command.reports_after(off)
        };
        for line in [
            &["yw", "status"][..],
            &["yw", "whoami"],
            &["yw", "ready"],
            &["yw", "claim", "12"],
            &["yw", "release", "12"],
            &["yw", "inbox"],
            &["yw", "slot", "list"],
            &["yw", "check", "src/a.rs"],
            &[
                "yw",
                "feedback",
                "false-refusal",
                "r-7f3a51",
                "--reason",
                "free",
            ],
            &["yw", "admin", "force-release", "12"],
        ] {
            assert!(reports(line, false), "{line:?}");
            assert!(
                reports(line, true),
                "the switch silences hooks only: {line:?}"
            );
        }
        for line in [
            &["yw", "sync"][..],
            &["yw", "sync", "--report"],
            &["yw", "mcp"],
            &["yw", "mcp", "--host", "neutral"],
            &["yw", "self-update"],
        ] {
            assert!(!reports(line, false), "{line:?}");
        }
        assert!(reports(&["yw", "check", "--push"], false));
        assert!(!reports(&["yw", "check", "--push"], true));
    }

    #[test]
    fn a_takeover_needs_no_reason() {
        let reason = |line: &[&str]| {
            let Invocation::Service(Command::Takeover(args)) =
                Cli::try_parse_from(line).unwrap().command
            else {
                panic!("{line:?} is no takeover");
            };
            args.reason
        };
        assert_eq!(reason(&["yw", "takeover", "12"]), None);
        assert_eq!(
            reason(&["yw", "takeover", "12", "--reason", "alice is away"]).as_deref(),
            Some("alice is away")
        );
    }

    #[test]
    fn a_persons_commands_wait_longer_than_the_sync_the_tool_server_and_gits_hooks() {
        let options = |line: &[&str]| {
            let Invocation::Service(command) = Cli::try_parse_from(line).unwrap().command else {
                panic!("{line:?} is no command of the server");
            };
            command.client_options()
        };
        for line in [
            &["yw", "login"][..],
            &["yw", "whoami"],
            &["yw", "status"],
            &["yw", "claim", "12"],
            &["yw", "check", "src/a.rs"],
            &["yw", "admin", "token", "rotate", "bob"],
            &["yw", "admin", "member", "add", "carol", "--name", "Carol"],
        ] {
            assert_eq!(options(line), ClientOptions::for_person(), "{line:?}");
        }
        for line in [
            &["yw", "sync"][..],
            &["yw", "sync", "--report"],
            &["yw", "mcp"],
            &["yw", "check", "--push"],
            &["yw", "check", "--push", "--remote", "origin"],
            &["yw", "check", "--git-range", "origin/main..HEAD"],
        ] {
            assert_eq!(options(line), ClientOptions::default(), "{line:?}");
        }
    }

    use clap::CommandFactory;

    use super::*;

    #[test]
    fn the_command_line_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn a_check_takes_paths_or_a_range_but_not_both() {
        assert!(Cli::try_parse_from(["yw", "check", "a.rs", "b.rs"]).is_ok());
        assert!(Cli::try_parse_from(["yw", "check", "--git-range", "a..b"]).is_ok());
        assert!(
            Cli::try_parse_from(["yw", "check", "--git-range", "a..b", "--author", "me"]).is_ok()
        );
        assert!(Cli::try_parse_from(["yw", "check"]).is_err());
        assert!(Cli::try_parse_from(["yw", "check", "a.rs", "--git-range", "a..b"]).is_err());
        assert!(Cli::try_parse_from(["yw", "check", "a.rs", "--author", "me"]).is_err());
    }

    #[test]
    fn a_message_goes_to_members_or_the_project() {
        let parse = |args: &[&str]| Cli::try_parse_from(args.iter().copied());
        assert!(parse(&["yw", "send", "--to", "bob", "--subject", "s", "hi"]).is_ok());
        assert!(parse(&["yw", "send", "--project", "--subject", "s", "-"]).is_ok());
        assert!(parse(&["yw", "send", "--subject", "s", "hi"]).is_err());
        assert!(parse(&["yw", "send", "--to", "Bob", "--subject", "s", "hi"]).is_err());
    }

    #[test]
    fn a_read_names_one_conversation_yw_or_an_item() {
        let parse = |args: &[&str]| Cli::try_parse_from(args.iter().copied());
        let read = |args: &[&str]| {
            let Invocation::Service(Command::Read(read)) = parse(args).unwrap().command else {
                panic!("not a read: {args:?}");
            };
            read
        };
        let one = read(&["yw", "read", "41"]);
        assert_eq!(
            (one.id, one.yw, one.item.is_none()),
            (Some(ThreadId(41)), false, true)
        );
        let yw = read(&["yw", "read", "--yw"]);
        assert_eq!((yw.id, yw.yw), (None, true));
        let older = read(&["yw", "read", "--dibs"]);
        assert_eq!((older.id, older.yw), (None, true), "--dibs is --yw");
        let item = read(&["yw", "read", "--item", "gh:acme/widgets#42"]);
        assert_eq!(
            item.item.map(|key| key.to_string()).as_deref(),
            Some("gh:acme/widgets#42")
        );
        assert!(parse(&["yw", "read"]).is_err());
        assert!(parse(&["yw", "read", "41", "--yw"]).is_err());
        assert!(parse(&["yw", "read", "41", "--item", "12"]).is_err());
        assert!(parse(&["yw", "read", "--yw", "--item", "12"]).is_err());
        assert!(parse(&["yw", "read", "41", "--dibs"]).is_err());
    }

    #[test]
    fn a_hook_names_its_host_and_event() {
        let Invocation::Hook(hook) = Cli::try_parse_from(["yw", "hook", "neutral", "after-tool"])
            .unwrap()
            .command
        else {
            panic!("not a hook");
        };
        assert_eq!(
            (hook.host.as_str(), hook.event.as_str()),
            ("neutral", "after-tool")
        );
        assert!(Cli::try_parse_from(["yw", "sync", "--session", "s"]).is_err());
        assert!(Cli::try_parse_from(["yw", "sync", "--host", "neutral", "--session", "s"]).is_ok());
        assert!(Cli::try_parse_from(["yw", "sync", "--update", "--quiet"]).is_ok());
        assert!(Cli::try_parse_from(["yw", "self-update", "--version", "v1.2.3"]).is_ok());
    }

    #[test]
    fn a_worktree_take_waits_at_most_fourteen_minutes_and_a_release_names_one_holder() {
        assert!(Cli::try_parse_from(["yw", "worktree", "take"]).is_ok());
        assert!(
            Cli::try_parse_from([
                "yw",
                "worktree",
                "take",
                "--agent",
                "a1",
                "--wait",
                "14m",
                "--deadline",
                "14m"
            ])
            .is_ok()
        );
        assert!(Cli::try_parse_from(["yw", "worktree", "take", "--wait", "15m"]).is_err());
        assert!(Cli::try_parse_from(["yw", "worktree", "take", "--agent", "a b"]).is_err());
        assert!(Cli::try_parse_from(["yw", "worktree", "release"]).is_ok());
        assert!(Cli::try_parse_from(["yw", "worktree", "release", "worktree2"]).is_ok());
        assert!(
            Cli::try_parse_from(["yw", "worktree", "release", "worktree2", "--agent", "a1"])
                .is_err()
        );
        assert!(Cli::try_parse_from(["yw", "worktree", "release", "Worktree2"]).is_err());
        assert!(Cli::try_parse_from(["yw", "worktree", "prepare"]).is_err());
        assert!(Cli::try_parse_from(["yw", "worktree", "prepare", "--all"]).is_ok());
        assert!(Cli::try_parse_from(["yw", "worktree", "prepare", "worktree1", "--all"]).is_err());
        assert!(Cli::try_parse_from(["yw", "worktree", "beat", "worktree1"]).is_ok());
        assert!(Cli::try_parse_from(["yw", "worktree", "beat"]).is_err());
        assert!(Cli::try_parse_from(["yw", "worktree", "upkeep"]).is_ok());
    }

    #[test]
    fn a_dependency_names_both_items() {
        let Invocation::Service(Command::Dep(DepCommand::Add(dep))) =
            Cli::try_parse_from(["yw", "dep", "add", "gh:Acme/Web#1", "--blocked-by", "12"])
                .unwrap()
                .command
        else {
            panic!("not a dependency");
        };
        assert_eq!(dep.key.to_string(), "gh:acme/web#1");
        assert_eq!(dep.blocked_by.to_string(), "12");
        assert!(Cli::try_parse_from(["yw", "dep", "rm", "1"]).is_err());
        assert!(Cli::try_parse_from(["yw", "ready"]).is_ok());
    }

    #[test]
    fn keys_are_ids_or_references() {
        let Invocation::Service(Command::Claim(claim)) =
            Cli::try_parse_from(["yw", "claim", "gh:acme/api#4", "--area", "billing"])
                .unwrap()
                .command
        else {
            panic!("not a claim");
        };
        assert_eq!(
            claim.key.as_ref().map(ToString::to_string).as_deref(),
            Some("gh:acme/api#4")
        );
        assert_eq!(claim.areas, ["billing"]);
        assert!(claim.action.is_none());
        let Invocation::Service(Command::Claim(review)) = Cli::try_parse_from([
            "yw",
            "claim",
            "review",
            "42",
            "--pr",
            "acme/api#7",
            "--more",
        ])
        .unwrap()
        .command
        else {
            panic!("not a claim");
        };
        let Some(ClaimAction::Review(review)) = review.action else {
            panic!("not a review");
        };
        assert_eq!(review.key.to_string(), "42");
        assert_eq!(
            review.pr.map(|pr| pr.to_string()).as_deref(),
            Some("acme/api#7")
        );
        assert!(review.more);
        assert!(
            Cli::try_parse_from(["yw", "claim", "review", "42", "--drop-pr", "acme/api#7"]).is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "yw",
                "claim",
                "review",
                "42",
                "--pr",
                "acme/api#7",
                "--drop-pr",
                "acme/api#8"
            ])
            .is_err()
        );
        let Invocation::Service(Command::Claim(debt)) =
            Cli::try_parse_from(["yw", "claim", "42", "--area", "billing", "--debt"])
                .unwrap()
                .command
        else {
            panic!("not a claim");
        };
        assert!(debt.debt);
        let Invocation::Service(Command::Claim(named)) = Cli::try_parse_from([
            "yw",
            "claim",
            "42",
            "--branch",
            "bob/42-refunds",
            "--branch",
            "web:bob/42-refunds",
        ])
        .unwrap()
        .command
        else {
            panic!("not a claim");
        };
        assert_eq!(
            named.branches,
            [
                NamedBranch::parse("bob/42-refunds").unwrap(),
                NamedBranch::parse("web:bob/42-refunds").unwrap()
            ]
        );
        assert!(Cli::try_parse_from(["yw", "claim", "42", "--branch", "api:"]).is_err());
        let Invocation::Service(Command::Claim(headed)) = Cli::try_parse_from([
            "yw",
            "claim",
            "review",
            "42",
            "--pr",
            "acme/api#7",
            "--head",
            "refs/heads/bob/42-refunds",
        ])
        .unwrap()
        .command
        else {
            panic!("not a claim");
        };
        let Some(ClaimAction::Review(headed)) = headed.action else {
            panic!("not a review");
        };
        assert_eq!(
            headed.head.as_ref().map(BranchName::as_str),
            Some("bob/42-refunds")
        );
        assert!(
            Cli::try_parse_from(["yw", "claim", "review", "42", "--head", "bob/42-refunds"])
                .is_err(),
            "a head needs the pull request it is the head of"
        );
        let Invocation::Service(Command::Claim(narrow)) = Cli::try_parse_from([
            "yw",
            "claim",
            "narrow",
            "42",
            "--area",
            "billing",
            "--area",
            "api:search",
        ])
        .unwrap()
        .command
        else {
            panic!("not a claim");
        };
        let Some(ClaimAction::Narrow(narrow)) = narrow.action else {
            panic!("not a narrowing");
        };
        assert_eq!(narrow.key.to_string(), "42");
        assert_eq!(narrow.areas, ["billing", "api:search"]);
        assert!(Cli::try_parse_from(["yw", "claim", "narrow", "42"]).is_err());
        assert!(Cli::try_parse_from(["yw", "claim"]).is_err());
        assert!(Cli::try_parse_from(["yw", "claim", "review", "42"]).is_err());
        assert!(Cli::try_parse_from(["yw", "claim", "review", "42", "--pr", "acme/api"]).is_err());
        assert!(Cli::try_parse_from(["yw", "release", "not a key"]).is_err());
        assert!(Cli::try_parse_from(["yw", "thread", "0"]).is_err());
    }
}
