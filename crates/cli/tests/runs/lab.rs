//! A place to try `yw run` against a real server: the project `acme` with alice signed in, a
//! checkout of `acme/api` whose pushes go to a local remote, `refund.rs` to fix, and scripts in
//! place of the agent's program and `gh`. The scripts can end the run's process in each state, as
//! a crash or a closed laptop would.
//!
//! Each host's tests bring the script of their own program; this file names none.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use tempfile::TempDir;

use yw_test_server::{Person, TestServer, two_repositories};

/// The address the project knows `api` by.
pub const API_REMOTE: &str = "https://github.com/acme/api.git";

/// `gh` as far as a run uses it, keeping a pull request for each head. A file `crash-create` beside
/// it ends the run's process right after it opened one, once; `state` holds what `pr view` says.
const GH: &str = r#"#!/bin/sh
here=$(cd "$(dirname "$0")" && pwd)
what="$1 $2"
head=
for argument in "$@"; do
  [ "$previous" = --head ] && head=$argument
  previous=$argument
done
mkdir -p "$here/prs"
file="$here/prs/$(echo "$head" | tr / _)"
case "$what" in
"pr list")
  if [ -f "$file" ]; then echo "[{\"url\":\"https://github.com/acme/api/pull/$(cat "$file")\"}]"; else echo '[]'; fi ;;
"pr create")
  for argument in "$@"; do
    [ "$previous" = --body ] && printf '%s' "$argument" > "$here/body"
    previous=$argument
  done
  n=$(( $(ls "$here/prs" | wc -l) + 7 ))
  echo $n > "$file"
  echo create >> "$here/creates"
  if [ -f "$here/crash-create" ]; then rm "$here/crash-create"; kill -9 $PPID; exit 1; fi
  echo "https://github.com/acme/api/pull/$n" ;;
"pr view") echo "{\"state\":\"$(cat "$here/state" 2>/dev/null || echo OPEN)\"}" ;;
*) exit 2 ;;
esac
"#;

/// The program a run starts, as a test gives it.
pub struct Program<'a> {
    /// Its name in `run.toml`.
    pub name: &'a str,
    /// The command a run starts.
    pub command: &'a str,
    /// Its script, where `@YW@` stands for the path of `yw`. It counts its calls in
    /// `<implement|review>-count` beside it, and adds a line naming each to `<command>-calls`.
    pub script: &'a str,
}

pub struct Lab {
    pub server: TestServer,
    pub alice: Person,
    pub root: TempDir,
    pub api: PathBuf,
    pub bin: PathBuf,
}

impl Lab {
    /// The lab, with `programs` installed, `run.toml` naming the first to implement and checking
    /// for the fix unless `checked` is false. A file `crash-check` beside the scripts ends the run's
    /// process in its check, once.
    pub fn new(programs: &[Program<'_>], checked: bool) -> Self {
        let server = TestServer::start().unwrap();
        let alice = server.project("acme", "alice").unwrap();
        server.settings(&alice, two_repositories()).unwrap();
        let root = tempfile::tempdir().unwrap();
        let api = root.path().join("api");
        let bin = root.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let lab = Self {
            server,
            alice,
            root,
            api,
            bin,
        };
        lab.sign_in();
        lab.checkout();
        let scripts = programs
            .iter()
            .map(|program| {
                let script = program.script.replace("@YW@", env!("CARGO_BIN_EXE_yw"));
                (program.command, script)
            })
            .chain([("gh", GH.to_owned())]);
        for (name, script) in scripts {
            fs::write(lab.bin.join(name), script).unwrap();
            let made = Command::new("chmod")
                .arg("+x")
                .arg(lab.bin.join(name))
                .status()
                .unwrap();
            assert!(made.success());
        }
        if checked {
            let crash = lab.bin.join("crash-check");
            write(
                &lab.api,
                ".git/yw/run.toml",
                &format!(
                    "[run]\nbase = \"main\"\nimplementer = \"{1}\"\n[[run.checks]]\nname = \"tests\"\ncommand = \"if [ -f {0} ]; then rm {0}; kill -9 $PPID; fi; grep -q skip_zero refund.rs\"\n",
                    crash.display(),
                    programs.first().map_or("", |program| program.name)
                ),
            );
        }
        lab
    }

    fn home(&self) -> PathBuf {
        self.root.path().join("alice")
    }

    fn sign_in(&self) {
        let mut login = self
            .process_in(self.root.path(), &["login", "--server", &self.server.url()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        if let Some(mut input) = login.stdin.take() {
            writeln!(input, "{}", self.alice.token).unwrap();
        }
        let out = login.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", text(&out.stderr));
    }

    fn checkout(&self) {
        fs::create_dir_all(&self.api).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.name", "Alice"],
            &["config", "user.email", "alice@example.com"],
            &["config", "commit.gpgsign", "false"],
            &["remote", "add", "origin", API_REMOTE],
        ] {
            git(&self.api, args);
        }
        let config = format!(
            "server = \"{}\"\nproject = \"acme\"\nrepo = \"api\"\n",
            self.server.url()
        );
        write(&self.api, ".yw.toml", &config);
        write(&self.api, "refund.rs", "fn refund() { charge() }\n");
        git(&self.api, &["add", "-A"]);
        git(&self.api, &["commit", "-q", "-m", "refund"]);
        let remote = self.remote();
        git(
            self.root.path(),
            &["init", "-q", "--bare", &remote.to_string_lossy()],
        );
        git(&self.api, &["config", &self.push_rewrite(), API_REMOTE]);
    }

    /// The remote the checkout's pushes go to.
    pub fn remote(&self) -> PathBuf {
        self.root.path().join("remote.git")
    }

    /// The setting that sends the checkout's pushes to [`Lab::remote`].
    pub fn push_rewrite(&self) -> String {
        format!("url.{}.pushInsteadOf", self.remote().display())
    }

    /// `yw` as alice in the checkout, with nothing of the test's environment: the scripts and the
    /// system's own commands are all its path holds, so no program installed on the machine runs.
    pub fn process(&self, args: &[&str]) -> Command {
        self.process_in(&self.api, args)
    }

    fn process_in(&self, cwd: &Path, args: &[&str]) -> Command {
        let home = self.home();
        let path = format!("{}:/usr/bin:/bin", self.bin.display());
        let mut command = Command::new(env!("CARGO_BIN_EXE_yw"));
        command
            .current_dir(cwd)
            .env_clear()
            .env("PATH", path)
            .env("HOME", &home)
            .env("YW_CONFIG_DIR", home.join("config"))
            .env("YW_STATE_DIR", home.join("state"))
            .args(args);
        command
    }

    pub fn yw(&self, args: &[&str]) -> Output {
        self.process(args).output().unwrap()
    }

    /// A new item `gh:acme/api#<number>`.
    pub fn item(&self, number: u32, title: &str) -> String {
        let reference = format!("gh:acme/api#{number}");
        let created = self.yw(&["new", &reference, "--title", title]);
        assert!(created.status.success(), "{}", text(&created.stderr));
        reference
    }

    pub fn item_json(&self, reference: &str) -> Value {
        let out = self.yw(&["item", reference, "--json"]);
        serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|_| panic!("not JSON: {}", text(&out.stdout)))
    }

    /// The branch of a run of `reference` titled "Skip refunds of zero".
    pub fn branch(&self, reference: &str) -> String {
        let id = self.item_json(reference)["item"]["id"].to_string();
        format!("alice/{id}-skip-refunds-of-zero")
    }

    /// The run's key, from the first line `yw run` printed.
    pub fn key(output: &Output) -> String {
        Self::key_in(&text(&output.stdout))
    }

    pub fn key_in(line: &str) -> String {
        line.split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_owned()
    }

    /// How often the program was started for `what`, `implement` or `review`.
    pub fn calls(&self, what: &str) -> u32 {
        fs::read_to_string(self.bin.join(format!("{what}-count")))
            .map(|count| count.trim().parse().unwrap_or(0))
            .unwrap_or(0)
    }

    /// What `command` was started for, in order, a line each.
    pub fn calls_of(&self, command: &str) -> String {
        fs::read_to_string(self.bin.join(format!("{command}-calls"))).unwrap_or_default()
    }

    /// How many pull requests were opened.
    pub fn creates(&self) -> usize {
        fs::read_to_string(self.bin.join("creates"))
            .unwrap_or_default()
            .lines()
            .count()
    }
}

pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", text(&out.stderr));
    text(&out.stdout)
}

pub fn write(dir: &Path, path: &str, content: &str) {
    let file = dir.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, content).unwrap();
}

pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}
