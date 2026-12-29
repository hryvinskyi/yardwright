//! Messages, and what tells a person of them, as clap reads them.

use std::path::PathBuf;

use clap::{ArgGroup, Args, Subcommand};

use yw_domain::escalation::EscalationReason;
use yw_domain::handle::Handle;
use yw_domain::ids::{MessageId, ThreadId};
use yw_domain::item::ItemKey;
use yw_domain::message::{Importance, Subject};
use yw_domain::notify::ChannelKind;
use yw_domain::report::RefusalId;
use yw_domain::slot::SlotName;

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
