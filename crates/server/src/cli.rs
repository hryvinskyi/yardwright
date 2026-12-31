//! The command line of `yw-server`: serving, which is what it does with no command, and the
//! operator's commands on its database file.

use std::path::PathBuf;

use clap::{ArgGroup, Args, Parser, Subcommand, ValueEnum};

use yw_app::public_url::PublicUrl;
use yw_domain::colour::Colour;
use yw_domain::handle::Handle;
use yw_domain::member::{DisplayName, ExternalLogin, Role};
use yw_domain::project::{ProjectName, ProjectNameError, ProjectSlug};

/// `yw-server`.
#[derive(Debug, Parser)]
#[command(
    name = "yw-server",
    version,
    about = "The yw server, and the operator's commands on its database",
    long_about = "The yw server, and the operator's commands on its database.\n\nEvery command \
                  but restore reads the database and the snapshot settings from YW_DATABASE, \
                  YW_SNAPSHOT_DIR, YW_SNAPSHOT_EVERY and YW_SNAPSHOT_KEEP, as the server \
                  does; admin project import reads the key file YW_TOKEN_KEY_FILE names too."
)]
pub struct Cli {
    /// What to do; serving when nothing is named.
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// The commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Serve the API and the pages until SIGTERM or Ctrl-C (the default).
    Serve,
    /// Create and delete projects, add members, rotate tokens, move projects between servers and take
    /// snapshots.
    #[command(subcommand)]
    Admin(AdminCommand),
    /// Restore a snapshot into a new database file. Run it with no server on that file.
    Restore(RestoreArgs),
    /// Bring the database's schema up to date. Run it with no server on the file.
    Migrate,
}

/// `yw-server admin`.
#[derive(Debug, Subcommand)]
pub enum AdminCommand {
    /// Create a project with its first admin and print the admin's token, once.
    Init(InitArgs),
    /// Manage a project's members.
    #[command(subcommand)]
    Member(MemberCommand),
    /// Manage members' tokens.
    #[command(subcommand)]
    Token(TokenCommand),
    /// Delete a conversation at once.
    #[command(subcommand)]
    Thread(ThreadCommand),
    /// Change how a project looks, delete it, or move it to another server.
    #[command(subcommand)]
    Project(ProjectCommand),
    /// Write one snapshot into YW_SNAPSHOT_DIR now and delete those past YW_SNAPSHOT_KEEP.
    Snapshot,
}

/// `yw-server admin init`.
#[derive(Debug, Args)]
pub struct InitArgs {
    /// The project's slug.
    #[arg(long, value_parser = ProjectSlug::parse)]
    pub project: ProjectSlug,
    /// The first admin's handle.
    #[arg(long, value_parser = Handle::parse)]
    pub admin: Handle,
    /// The name shown for the admin.
    #[arg(long, value_parser = DisplayName::parse)]
    pub name: DisplayName,
    /// The admin's login in the outside tracker.
    #[arg(long, value_parser = ExternalLogin::parse)]
    pub login: Option<ExternalLogin>,
}

/// `yw-server admin member`.
#[derive(Debug, Subcommand)]
pub enum MemberCommand {
    /// Add a member to a project and print their first token, once.
    Add(MemberAddArgs),
    /// Remove a member from a project: revoke their tokens, end their browser sessions, release
    /// their claims and slots and take them out of slot queues. Their messages stay.
    Remove(MemberRemoveArgs),
}

/// `yw-server admin member remove`.
#[derive(Debug, Args)]
pub struct MemberRemoveArgs {
    /// The project's slug.
    #[arg(long, value_parser = ProjectSlug::parse)]
    pub project: ProjectSlug,
    /// Their handle.
    #[arg(value_parser = Handle::parse)]
    pub handle: Handle,
}

/// `yw-server admin thread`.
#[derive(Debug, Subcommand)]
pub enum ThreadCommand {
    /// Delete a conversation and every message in it; the log keeps only that it was deleted.
    Delete(ThreadDeleteArgs),
}

/// `yw-server admin thread delete`.
#[derive(Debug, Args)]
pub struct ThreadDeleteArgs {
    /// The project's slug.
    #[arg(long, value_parser = ProjectSlug::parse)]
    pub project: ProjectSlug,
    /// The conversation's id.
    #[arg(value_parser = clap::value_parser!(u64).range(1..))]
    pub thread: u64,
}

/// `yw-server admin project`.
#[derive(Debug, Subcommand)]
pub enum ProjectCommand {
    /// Write a project to a file another server imports it from. From then on it can only be read
    /// here.
    Export(ProjectExportArgs),
    /// Read a project from the file another server exported it to, and serve it here.
    Import(ProjectImportArgs),
    /// Serve a project here again that was exported: its members can change it again.
    Reopen(ProjectReopenArgs),
    /// Give a project another name or another colour.
    Set(ProjectSetArgs),
    /// Delete a project: for 7 days it can only be read, and then it is erased.
    Delete(ProjectDeleteArgs),
    /// Keep a project that is to be deleted: its members can change it again.
    Keep(ProjectKeepArgs),
}

/// `yw-server admin project export`.
#[derive(Debug, Args)]
pub struct ProjectExportArgs {
    /// The project's slug.
    #[arg(value_parser = ProjectSlug::parse)]
    pub project: ProjectSlug,
    /// The file to write; it must not exist.
    #[arg(long, value_name = "FILE")]
    pub to: PathBuf,
    /// The address of the server it moves to, such as https://yw.example.com; members who change
    /// something here are told it.
    #[arg(long, value_name = "URL", value_parser = PublicUrl::parse)]
    pub moved_to: Option<PublicUrl>,
}

/// `yw-server admin project import`.
#[derive(Debug, Args)]
pub struct ProjectImportArgs {
    /// The file the other server wrote.
    pub file: PathBuf,
    /// The slug it gets here, in place of its own.
    #[arg(long = "as", value_name = "SLUG", value_parser = ProjectSlug::parse)]
    pub named: Option<ProjectSlug>,
    /// The key file the other server encrypted its members' GitHub tokens under, the one its
    /// YW_TOKEN_KEY_FILE names. Without it those tokens are not kept.
    #[arg(long, value_name = "FILE")]
    pub source_key: Option<PathBuf>,
}

/// `yw-server admin project reopen`.
#[derive(Debug, Args)]
pub struct ProjectReopenArgs {
    /// The project's slug.
    #[arg(value_parser = ProjectSlug::parse)]
    pub project: ProjectSlug,
}

/// `yw-server admin project set`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("look").required(true).multiple(true).args(["name", "colour"])))]
pub struct ProjectSetArgs {
    /// The project's slug, which stays as it is.
    #[arg(value_parser = ProjectSlug::parse)]
    pub project: ProjectSlug,
    /// The name people see. An empty one takes the name away, and people see the slug.
    #[arg(long, value_parser = NameArg::parse)]
    pub name: Option<NameArg>,
    /// Its colour: gray, red, orange, green, teal, blue, violet or pink.
    #[arg(long, value_parser = Colour::parse)]
    pub colour: Option<Colour>,
}

/// The name a project is to have; `None` for none of its own.
#[derive(Debug, Clone)]
pub struct NameArg(pub Option<ProjectName>);

impl NameArg {
    fn parse(text: &str) -> Result<Self, ProjectNameError> {
        if text.trim().is_empty() {
            return Ok(Self(None));
        }
        ProjectName::parse(text).map(|name| Self(Some(name)))
    }
}

/// `yw-server admin project delete`.
#[derive(Debug, Args)]
pub struct ProjectDeleteArgs {
    /// The project's slug.
    #[arg(value_parser = ProjectSlug::parse)]
    pub project: ProjectSlug,
    /// Erase it at once. Only a project that moved to another server, or is to be deleted already,
    /// goes this way.
    #[arg(long)]
    pub now: bool,
}

/// `yw-server admin project keep`.
#[derive(Debug, Args)]
pub struct ProjectKeepArgs {
    /// The project's slug.
    #[arg(value_parser = ProjectSlug::parse)]
    pub project: ProjectSlug,
}

/// `yw-server admin member add`.
#[derive(Debug, Args)]
pub struct MemberAddArgs {
    /// The project's slug.
    #[arg(long, value_parser = ProjectSlug::parse)]
    pub project: ProjectSlug,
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

/// `yw-server admin token`.
#[derive(Debug, Subcommand)]
pub enum TokenCommand {
    /// Revoke every token of a member and print a new one, once.
    Rotate(RotateArgs),
}

/// `yw-server admin token rotate`.
#[derive(Debug, Args)]
pub struct RotateArgs {
    /// The project's slug.
    #[arg(value_parser = ProjectSlug::parse)]
    pub project: ProjectSlug,
    /// The member's handle.
    #[arg(value_parser = Handle::parse)]
    pub handle: Handle,
}

/// `yw-server restore`.
#[derive(Debug, Args)]
pub struct RestoreArgs {
    /// The snapshot file.
    pub snapshot: PathBuf,
    /// The database file to create; it must not exist.
    #[arg(long)]
    pub to: PathBuf,
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn the_command_line_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn no_command_means_serving() {
        let cli = Cli::try_parse_from(["yw-server"]).unwrap();
        assert!(cli.command.is_none());
        let cli = Cli::try_parse_from(["yw-server", "serve"]).unwrap();
        assert!(matches!(cli.command, Some(Command::Serve)));
    }

    #[test]
    fn the_admin_commands_take_their_values_in_their_types() {
        let cli = Cli::try_parse_from([
            "yw-server",
            "admin",
            "init",
            "--project",
            "widgets",
            "--admin",
            "alice",
            "--name",
            "Alice",
        ])
        .unwrap();
        let Some(Command::Admin(AdminCommand::Init(init))) = cli.command else {
            panic!("not an init");
        };
        assert_eq!(init.project.as_str(), "widgets");
        assert_eq!(init.admin.as_str(), "alice");
        assert!(init.login.is_none());

        let cli = Cli::try_parse_from(["yw-server", "admin", "token", "rotate", "widgets", "bob"])
            .unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Admin(AdminCommand::Token(TokenCommand::Rotate(_))))
        ));
        assert!(
            Cli::try_parse_from([
                "yw-server",
                "admin",
                "init",
                "--project",
                "Not A Slug",
                "--admin",
                "alice",
                "--name",
                "Alice",
            ])
            .is_err()
        );
    }

    #[test]
    fn a_member_is_added_with_a_role_member_by_default() {
        let add = |extra: &[&str]| {
            let mut args = vec![
                "yw-server",
                "admin",
                "member",
                "add",
                "board",
                "--project",
                "widgets",
                "--name",
                "Board",
            ];
            args.extend_from_slice(extra);
            Cli::try_parse_from(args)
        };
        let role = |extra: &[&str]| {
            let Some(Command::Admin(AdminCommand::Member(MemberCommand::Add(args)))) =
                add(extra).unwrap().command
            else {
                panic!("not a member add");
            };
            Role::from(args.role)
        };
        assert_eq!(role(&[]), Role::Member);
        assert_eq!(role(&["--role", "importer"]), Role::Importer);
        assert_eq!(role(&["--role", "admin"]), Role::Admin);
        assert!(add(&["--role", "owner"]).is_err());
        assert!(add(&["--admin"]).is_err());
    }

    #[test]
    fn a_member_is_removed_and_a_thread_deleted_by_name_and_id() {
        let cli = Cli::try_parse_from([
            "yw-server",
            "admin",
            "member",
            "remove",
            "bob",
            "--project",
            "widgets",
        ])
        .unwrap();
        let Some(Command::Admin(AdminCommand::Member(MemberCommand::Remove(args)))) = cli.command
        else {
            panic!("not a member remove");
        };
        assert_eq!(args.handle.as_str(), "bob");
        assert!(
            Cli::try_parse_from(["yw-server", "admin", "member", "remove", "bob"]).is_err(),
            "the project is named"
        );
        let cli = Cli::try_parse_from([
            "yw-server",
            "admin",
            "thread",
            "delete",
            "31",
            "--project",
            "widgets",
        ])
        .unwrap();
        let Some(Command::Admin(AdminCommand::Thread(ThreadCommand::Delete(args)))) = cli.command
        else {
            panic!("not a thread delete");
        };
        assert_eq!(args.thread, 31);
        assert!(
            Cli::try_parse_from([
                "yw-server",
                "admin",
                "thread",
                "delete",
                "0",
                "--project",
                "widgets"
            ])
            .is_err()
        );
    }

    #[test]
    fn a_members_github_login_is_their_outside_login() {
        let cli = Cli::try_parse_from([
            "yw-server",
            "admin",
            "member",
            "add",
            "bob",
            "--project",
            "widgets",
            "--name",
            "Bob",
            "--github",
            "bob-gh",
        ])
        .unwrap();
        let Some(Command::Admin(AdminCommand::Member(MemberCommand::Add(args)))) = cli.command
        else {
            panic!("not a member add");
        };
        assert_eq!(
            args.login.map(|login| login.to_string()).as_deref(),
            Some("bob-gh")
        );
    }

    #[test]
    fn a_restore_names_its_target() {
        assert!(Cli::try_parse_from(["yw-server", "restore", "snap.db"]).is_err());
        let cli =
            Cli::try_parse_from(["yw-server", "restore", "snap.db", "--to", "yw.db"]).unwrap();
        let Some(Command::Restore(args)) = cli.command else {
            panic!("not a restore");
        };
        assert_eq!(args.to, PathBuf::from("yw.db"));
    }
}
