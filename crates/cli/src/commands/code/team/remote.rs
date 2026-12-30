//! Where a branch stands at the remote at this moment, as Git is told by `origin`.

use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;
use tokio::time::timeout;
use yw_code_model::snapshot::Revision;
use yw_domain::radar::BranchName;

/// How long the remote is waited for in all.
const PATIENCE: Duration = Duration::from_secs(10);

/// The commit that `origin` says a branch stands at. None when it has no such branch, does not answer in
/// time, or wants something from a person: nobody is asked anything.
pub async fn stands_at(
    root: &Path,
    branch: &BranchName,
    env: &HashMap<String, String>,
) -> Option<Revision> {
    timeout(PATIENCE, asked(root, branch, env)).await.ok()?
}

async fn asked(
    root: &Path,
    branch: &BranchName,
    env: &HashMap<String, String>,
) -> Option<Revision> {
    let reference = format!("refs/heads/{branch}");
    let mut command = git(root);
    command
        // An empty program is none, and keeps Git from the one in its settings.
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_SSH_COMMAND", ssh(root, env).await)
        .args(["-c", "credential.interactive=false"])
        .args(["ls-remote", "--refs", "origin", &reference]);
    let told = said(command).await?;
    // Git names every branch whose name ends so.
    let mut lines = told.lines().filter_map(|line| line.split_once('\t'));
    let (commit, _) = lines.find(|(_, name)| *name == reference)?;
    Revision::parse(commit).ok()
}

/// The command by which Git reaches a remote over ssh, told to ask nobody: ssh asks at the terminal
/// itself, whatever Git was told.
async fn ssh(root: &Path, env: &HashMap<String, String>) -> String {
    let own = match env.get("GIT_SSH_COMMAND") {
        Some(own) => own.clone(),
        None => {
            let mut command = git(root);
            command.args(["config", "--get", "core.sshCommand"]);
            said(command).await.unwrap_or_default()
        }
    };
    let own = own.trim();
    let own = if own.is_empty() { "ssh" } else { own };
    format!("{own} -o BatchMode=yes")
}

fn git(root: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    command
}

/// What Git prints; none when it fails.
async fn said(mut command: Command) -> Option<String> {
    let done = command.output().await.ok()?;
    let told = String::from_utf8(done.stdout).ok()?;
    done.status.success().then_some(told)
}
