//! `yw admin` as clap reads it.

use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};

use yw_domain::handle::Handle;
use yw_domain::member::{DisplayName, ExternalLogin, Role};
use yw_domain::slot::SlotName;

use super::items::KeyArgs;
use super::messages::ThreadArgs;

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
