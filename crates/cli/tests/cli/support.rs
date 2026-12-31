//! A server with the project `acme` over two repositories, the admin `alice` and the member `bob`,
//! each with configuration and state directories of their own, and git checkouts to run in.

use std::fs;
#[cfg(unix)]
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Output;
#[cfg(unix)]
use std::process::Stdio;

use assert_cmd::Command;
use serde_json::Value;
use tempfile::TempDir;

use yw_domain::member::Role;
use yw_test_server::{Person, TestServer, two_repositories};

pub const API_REMOTE: &str = "https://github.com/acme/api.git";
pub const WEB_REMOTE: &str = "git@github.com:acme/web.git";

pub struct Setup {
    pub server: TestServer,
    pub alice: Person,
    pub bob: Person,
    pub root: TempDir,
}

impl Setup {
    /// The server and its people, both signed in through `yw login`.
    pub fn new() -> Self {
        Self::on(TestServer::start().unwrap())
    }

    /// As [`new`](Self::new), on a server that can tell its members through Slack, Telegram and
    /// mail, each pointed at a stand-in the test reads.
    pub fn with_channels() -> Self {
        Self::on(TestServer::with_channels().unwrap())
    }

    /// As [`new`](Self::new), on a server that keeps its members' tracker tokens and checks each
    /// with a stand-in for GitHub.
    pub fn with_tracker() -> Self {
        Self::on(TestServer::with_tracker().unwrap())
    }

    /// As [`new`](Self::new), on a server that keeps the code graphs its members publish.
    pub fn with_code_graphs() -> Self {
        Self::on(TestServer::with_code_graphs().unwrap())
    }

    fn on(server: TestServer) -> Self {
        let alice = server.project("acme", "alice").unwrap();
        let bob = server.member(&alice, "bob", Role::Member).unwrap();
        server.settings(&alice, two_repositories()).unwrap();
        let setup = Self {
            server,
            alice,
            bob,
            root: tempfile::tempdir().unwrap(),
        };
        for who in [&setup.alice, &setup.bob] {
            let out = setup.login(who, &who.token);
            assert!(out.status.success(), "{}", text(&out.stderr));
        }
        setup
    }

    /// The person's home for yw: `config/` and `state/`.
    pub fn home(&self, who: &Person) -> PathBuf {
        self.home_of(&who.handle)
    }

    /// The home of the person with this handle.
    pub fn home_of(&self, handle: &str) -> PathBuf {
        self.root.path().join("homes").join(handle)
    }

    /// A directory outside every checkout.
    pub fn elsewhere(&self) -> PathBuf {
        let dir = self.root.path().join("elsewhere");
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// `yw` run as `who` in `cwd`, its directories the person's own.
    pub fn yw(&self, who: &Person, cwd: &Path) -> Command {
        self.yw_as(&who.handle, cwd)
    }

    /// What `yw <args>` came to, run as the person with this handle outside every checkout.
    pub fn run(&self, handle: &str, args: &[&str]) -> Output {
        let mut yw = self.yw_as(handle, &self.elsewhere());
        yw.args(args).output().unwrap()
    }

    /// `yw` run as the person with this handle.
    pub fn yw_as(&self, handle: &str, cwd: &Path) -> Command {
        let home = self.home_of(handle);
        let mut command = Command::new(env!("CARGO_BIN_EXE_yw"));
        command
            .current_dir(cwd)
            .env("YW_CONFIG_DIR", home.join("config"))
            .env("YW_STATE_DIR", home.join("state"))
            .env_remove("DIBS_CONFIG_DIR")
            .env_remove("DIBS_STATE_DIR")
            .env_remove("YW_TOKEN")
            .env_remove("DIBS_TOKEN")
            .env_remove("YW_LOG")
            .env_remove("DIBS_LOG")
            .timeout(std::time::Duration::from_secs(60));
        command
    }

    /// `yw` as the person with this handle, as a plain process whose standard streams the test
    /// wires itself, its directories the person's own.
    pub fn process_as(&self, handle: &str, cwd: &Path) -> std::process::Command {
        let home = self.home_of(handle);
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_yw"));
        command
            .current_dir(cwd)
            .env("YW_CONFIG_DIR", home.join("config"))
            .env("YW_STATE_DIR", home.join("state"))
            .env_remove("DIBS_CONFIG_DIR")
            .env_remove("DIBS_STATE_DIR")
            .env_remove("YW_TOKEN")
            .env_remove("DIBS_TOKEN")
            .env_remove("YW_LOG")
            .env_remove("DIBS_LOG");
        command
    }

    /// `yw login --server <url>` as `who` with `token` on standard input, outside any checkout.
    pub fn login(&self, who: &Person, token: &str) -> Output {
        self.login_as(&who.handle, token)
    }

    /// `yw login` as the person with this handle.
    pub fn login_as(&self, handle: &str, token: &str) -> Output {
        self.yw_as(handle, &self.elsewhere())
            .args(["login", "--server", &self.server.url()])
            .write_stdin(format!("{token}\n"))
            .output()
            .unwrap()
    }

    /// A git checkout at `root/<name>` with `origin` and a `.yw.toml` naming this server, the
    /// project and `repo`, one commit made.
    pub fn checkout(&self, name: &str, repo: Option<&str>, origin: &str) -> PathBuf {
        let dir = self.root.path().join(name);
        make_checkout(&dir, &self.server.url(), "acme", repo, origin);
        dir
    }
}

/// A git repository at `dir` with `origin`, a `.yw.toml` and a first commit by `bob`. Git starts no
/// upkeep of its own in it: behind a commit it clears away the record of a worktree that is still
/// being added.
pub fn make_checkout(dir: &Path, server: &str, project: &str, repo: Option<&str>, origin: &str) {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "user.name", "Bob"]);
    git(dir, &["config", "user.email", "bob@example.com"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    git(dir, &["config", "maintenance.auto", "false"]);
    git(dir, &["remote", "add", "origin", origin]);
    let mut config = format!("server = \"{server}\"\nproject = \"{project}\"\n");
    if let Some(repo) = repo {
        config.push_str(&format!("repo = \"{repo}\"\n"));
    }
    fs::write(dir.join(".yw.toml"), config).unwrap();
    write(dir, "README.md", "hello\n");
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "start"]);
}

/// Runs git in `dir` and answers its standard output.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        text(&output.stderr)
    );
    text(&output.stdout)
}

/// Writes a file under `dir`, its directories made.
pub fn write(dir: &Path, path: &str, content: &str) {
    let file = dir.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, content).unwrap();
}

/// Puts a shell program that does what the `script` says at `path`.
///
/// Another process writes it. Linux starts no program that is open for writing, and one that a test beside this
/// one starts at that moment would hold the file open, had this process opened it.
#[cfg(unix)]
pub fn write_program(path: &Path, script: &str) {
    let mut writes = std::process::Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 700 \"$1\"", "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = writes.stdin.take().unwrap();
    let program = format!("#!/bin/sh\n{script}\n");
    input.write_all(program.as_bytes()).unwrap();
    drop(input);
    assert!(writes.wait().unwrap().success(), "{}", path.display());
}

pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

pub fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|_| panic!("not JSON: {}", text(&output.stdout)))
}

/// The exit status, with the output shown when it is not the one expected.
pub fn status(output: &Output) -> i32 {
    let code = output.status.code().unwrap();
    eprintln!(
        "exit {code}\nstdout: {}\nstderr: {}",
        text(&output.stdout),
        text(&output.stderr)
    );
    code
}
