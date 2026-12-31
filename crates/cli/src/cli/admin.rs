//! `yw admin` as clap reads it.

use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};

use yw_domain::colour::Colour;
use yw_domain::handle::Handle;
use yw_domain::ids::InvitationId;
use yw_domain::member::{DisplayName, ExternalLogin, PersonRole, Role};
use yw_domain::notify::MailAddress;
use yw_domain::project::{ProjectName, ProjectSlug};
use yw_domain::slot::SlotName;

use super::changes::OrNone;
use super::items::KeyArgs;
use super::messages::ThreadArgs;

/// `yw admin`.
#[derive(Debug, Subcommand)]
pub enum AdminCommand {
    /// Manage members.
    #[command(subcommand)]
    Member(MemberCommand),
    /// Invite a person, who joins by the link of the invitation: the browser opens it. The link is
    /// printed once.
    Invite(InviteArgs),
    /// Change how the project looks, make another one, or keep one that is to be deleted.
    ///
    /// No command of yw deletes a project. An admin does it in the browser, on the page of the project;
    /// the operator of the server does it there, with yw-server admin project delete.
    #[command(subcommand)]
    Project(ProjectCommand),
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

/// `yw admin member`.
#[derive(Debug, Subcommand)]
pub enum MemberCommand {
    /// Add a member and print their first token, once.
    Add(MemberAddArgs),
    /// Make a person an admin, or a member who is none.
    Role(MemberRoleArgs),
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

/// `yw admin member role`.
#[derive(Debug, Args)]
pub struct MemberRoleArgs {
    /// Their handle.
    #[arg(value_parser = Handle::parse)]
    pub handle: Handle,
    /// Their role from now on.
    #[arg(value_enum)]
    pub role: PersonRoleArg,
}

/// The role of a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PersonRoleArg {
    /// Works in the project and manages it.
    Admin,
    /// Works in the project.
    Member,
}

impl From<PersonRoleArg> for PersonRole {
    fn from(value: PersonRoleArg) -> Self {
        match value {
            PersonRoleArg::Admin => Self::Admin,
            PersonRoleArg::Member => Self::Member,
        }
    }
}

/// `yw admin invite`.
#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct InviteArgs {
    /// What to do with the invitations there are, in place of making one.
    #[command(subcommand)]
    pub action: Option<InviteAction>,
    /// The role of whoever joins.
    #[arg(long, value_enum, default_value = "member")]
    pub role: PersonRoleArg,
    /// An address the link goes to by mail as well.
    #[arg(long, value_parser = MailAddress::parse)]
    pub email: Option<MailAddress>,
}

/// What `yw admin invite` does with the invitations there are.
#[derive(Debug, Subcommand)]
pub enum InviteAction {
    /// List the project's invitations, newest first. One that is open no more is listed for 30 days.
    List,
    /// Withdraw an invitation: nobody joins by its link any more.
    Withdraw(InvitationArgs),
}

/// An invitation named by its number.
#[derive(Debug, Args)]
pub struct InvitationArgs {
    /// Its number, as yw admin invite list shows it.
    #[arg(value_parser = parse_invitation)]
    pub id: InvitationId,
}

fn parse_invitation(text: &str) -> Result<InvitationId, String> {
    let number = text.strip_prefix('#').unwrap_or(text).parse::<u64>().ok();
    number
        .filter(|id| *id > 0)
        .map(InvitationId)
        .ok_or_else(|| "an invitation is named by its number, such as 3".to_owned())
}

/// `yw admin project`.
#[derive(Debug, Subcommand)]
pub enum ProjectCommand {
    /// Give the project a name, a colour, or both.
    Set(ProjectSetArgs),
    /// Make another project on the same server, with you as its admin, and print your token for it,
    /// once. The server may leave that to its operator.
    New(ProjectNewArgs),
    /// Take the deletion of the project back.
    Keep,
}

/// `yw admin project set`.
#[derive(Debug, Args)]
#[group(required = true, multiple = true)]
pub struct ProjectSetArgs {
    /// The name everybody sees; an empty one takes the name away, and the project is called by its
    /// slug again.
    #[arg(long, value_parser = parse_name)]
    pub name: Option<OrNone<ProjectName>>,
    /// The colour that marks it: gray, red, orange, green, teal, blue, violet or pink.
    #[arg(long, value_parser = Colour::parse)]
    pub colour: Option<Colour>,
}

fn parse_name(text: &str) -> Result<OrNone<ProjectName>, String> {
    if text.trim().is_empty() {
        return Ok(OrNone(None));
    }
    let name = ProjectName::parse(text).map_err(|error| error.to_string())?;
    Ok(OrNone(Some(name)))
}

/// `yw admin project new`.
#[derive(Debug, Args)]
pub struct ProjectNewArgs {
    /// Its slug, which .yw.toml of its checkouts names and which never changes.
    #[arg(value_parser = ProjectSlug::parse)]
    pub slug: ProjectSlug,
    /// The name everybody sees; its slug unless given.
    #[arg(long, value_parser = ProjectName::parse)]
    pub name: Option<ProjectName>,
    /// The colour that marks it: gray, red, orange, green, teal, blue, violet or pink.
    #[arg(long, value_parser = Colour::parse)]
    pub colour: Option<Colour>,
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
