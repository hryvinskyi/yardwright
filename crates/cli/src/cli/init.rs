//! The arguments of `yw init`.

use std::path::PathBuf;

use clap::Args;
use yw_client::server_url::ServerUrl;
use yw_domain::project::ProjectSlug;
use yw_domain::repo::RepoId;

/// `yw init`.
#[derive(Debug, Args)]
pub struct InitArgs {
    /// Say what the project consists of and which commands it proposes, and write nothing.
    #[arg(
        long,
        conflicts_with_all = [
            "take", "leave", "set", "check", "server", "yes", "despite_runs",
        ]
    )]
    pub look: bool,
    /// Name also the commands that are in the run settings already, and those you left out before.
    #[arg(long)]
    pub all: bool,
    /// Have an extension look at the project too, by the path of its manifest, which lies outside the project.
    /// It gets every variable of this terminal that its manifest names. What it proposes is shown with its name, and
    /// yw init takes none of it unless you say --take.
    #[arg(long, value_name = "MANIFEST")]
    pub extension: Vec<PathBuf>,
    /// Take this command too.
    #[arg(long, value_name = "ID")]
    pub take: Vec<String>,
    /// Leave this command out. yw init does not propose it again until the project says something else.
    #[arg(long, value_name = "ID")]
    pub leave: Vec<String>,
    /// Take another command in the place of this one.
    #[arg(long, value_name = "ID=COMMAND")]
    pub set: Vec<String>,
    /// Add a check of your own.
    #[arg(long, value_name = "NAME=COMMAND")]
    pub check: Vec<String>,
    /// Name the server in the file .yw.toml, which leads everybody who works in the repository to its
    /// project. A file that is there stays as it is.
    #[arg(long, value_name = "URL", value_parser = ServerUrl::parse, requires = "project")]
    pub server: Option<ServerUrl>,
    /// The project on that server.
    #[arg(long, value_parser = ProjectSlug::parse, requires = "server")]
    pub project: Option<ProjectSlug>,
    /// Which of the project's repositories this one is, where it has several.
    #[arg(long, value_parser = RepoId::parse, requires = "server")]
    pub repo: Option<RepoId>,
    /// Run the checks of the run settings in this folder, one after another, and say which of them pass.
    #[arg(
        long,
        conflicts_with_all = [
            "look", "all", "extension", "take", "leave", "set", "check", "server",
            "despite_runs",
        ]
    )]
    pub run_checks: bool,
    /// Write, or run the checks, without asking.
    #[arg(long)]
    pub yes: bool,
    /// Change the commands although runs that are not over began with other ones. Such a run publishes
    /// nothing until the settings are again what it began with.
    #[arg(long)]
    pub despite_runs: bool,
}
