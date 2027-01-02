//! `yw extension`: an extension as its author tries it, on a machine without a server and a project.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;

use crate::support::{git, json, status, text, write, write_program};

/// What the program of an extension prints when the work passes.
const PASSED: &str =
    r#"echo '{"jsonrpc":"2.0","id":"1","result":{"outcome":"passed","covered":"1 file"}}'"#;

/// The work of a person, and an extension beside it.
struct Desk {
    root: TempDir,
}

impl Desk {
    /// A repository with the file `refund.rs`, and the extension `example.licences`, whose program does
    /// what the `script` says after it left the file `started`, and whose manifest says `more`.
    fn new(script: &str, more: &str) -> Self {
        let desk = Self {
            root: TempDir::new().unwrap(),
        };
        let work = desk.at("work");
        fs::create_dir(&work).unwrap();
        for command in [
            ["init", "--quiet"].as_slice(),
            &["config", "user.name", "Alice"],
            &["config", "user.email", "alice@example.com"],
            &["config", "commit.gpgsign", "false"],
        ] {
            git(&work, command);
        }
        write(&work, "refund.rs", "fn refund() {}\n");
        git(&work, &["add", "--all"]);
        git(&work, &["commit", "--quiet", "--message", "Refunds"]);
        write(
            &desk.at("licences"),
            "extension.toml",
            &format!(
                "contract = 1\nid = \"example.licences\"\nversion = \"1.4.0\"\nprotocols = [1]\n\
                 program = \"judge\"\noperations = [\"check\"]\n{more}"
            ),
        );
        write_program(
            &desk.at("licences/judge"),
            &format!("touch started\n{script}"),
        );
        desk
    }

    fn at(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn is_started(&self) -> bool {
        self.at("licences/started").exists()
    }

    /// `yw extension` with these `arguments`, in the folder of the work, on a terminal that has the variable
    /// `REGION` and a token.
    fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_yw"));
        command
            .arg("extension")
            .args(arguments)
            .current_dir(self.at("work"))
            .env_clear()
            .envs([("HOME", "/home/alice"), ("PATH", "/usr/bin:/bin")])
            .envs([("REGION", "eu"), ("TOKEN", "t-1")])
            .env("TMPDIR", self.root.path());
        command
    }

    /// `yw extension call` for the extension with these `more` arguments.
    fn call(&self, more: &[&str]) -> Output {
        let called = ["call", "../licences/extension.toml"];
        let arguments: Vec<&str> = called.iter().chain(more).copied().collect();
        self.command(&arguments).output().unwrap()
    }
}

/// What lies in the folder `at`, by name.
fn names_in(at: &Path) -> Vec<String> {
    let entries = fs::read_dir(at).unwrap();
    let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<String> = names.collect();
    names.sort();
    names
}

#[test]
fn an_extension_is_described_without_being_started() {
    let desk = Desk::new(
        PASSED,
        "variables = [\"REGION\"]\n[settings]\nallow = { type = \"texts\", required = true }\n",
    );
    let manifest = "../licences/extension.toml";
    let described = desk
        .command(&["check", manifest, "--json"])
        .output()
        .unwrap();
    assert_eq!(status(&described), 0);
    assert_eq!(
        json(&described),
        json!({
            "id": "example.licences",
            "version": "1.4.0",
            "made_as": "program",
            "protocol": 1,
            "operations": ["check"],
            "settings": {"allow": {"type": "texts", "required": true}},
            "variables": ["REGION"],
        })
    );
    let shown = desk.command(&["check", manifest]).output().unwrap();
    let shown = text(&shown.stdout);
    assert!(
        shown.contains("example.licences 1.4.0 can be plugged in"),
        "{shown}"
    );
    assert!(shown.contains("allow: a list of texts, needed"), "{shown}");
    assert!(!desk.is_started());

    fs::remove_file(desk.at("licences/judge")).unwrap();
    for (named, why) in [
        (
            manifest,
            "licences/extension.toml cannot be used: the program cannot be used",
        ),
        ("yw.licences", "there are: yw.headers"),
    ] {
        let refused = desk.command(&["check", named]).output().unwrap();
        assert_eq!(status(&refused), 2, "{named}");
        assert!(text(&refused.stderr).contains(why), "{named}: {refused:?}");
    }
}

#[test]
fn a_manifest_is_found_by_whatever_name_it_has_and_does_something_that_yw_asks_for() {
    let desk = Desk::new(PASSED, "");
    let manifest = desk.at("licences/extension.toml");
    let named = desk.at("licences/yw.toml");
    fs::copy(&manifest, &named).unwrap();
    let mut check = desk.command(&["check", "yw.toml", "--json"]);
    let check = check.current_dir(desk.at("licences")).output().unwrap();
    assert_eq!(status(&check), 0, "{check:?}");
    assert_eq!(json(&check)["id"], "example.licences");

    let later = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, later.replace("\"check\"", "\"rewrite\"")).unwrap();
    let mut check = desk.command(&["check", "../licences/extension.toml"]);
    let refused = check.output().unwrap();
    assert_eq!(status(&refused), 2, "{refused:?}");
    let said = text(&refused.stderr);
    let known = "it asks for: check, discover, publish, published, provide, execute, release";
    assert!(said.contains(known), "{said}");

    let lends = "\"provide\", \"execute\", \"release\"";
    fs::write(&manifest, later.replace("\"check\"", lends)).unwrap();
    let mut check = desk.command(&["check", "../licences/extension.toml"]);
    let lends = check.output().unwrap();
    assert_eq!(status(&lends), 0, "{lends:?}");
}

#[test]
fn what_a_stranger_wrote_does_nothing_to_the_terminal_that_it_is_told_on() {
    let desk = Desk::new(PASSED, "\"\\u001b[2J\" = 1\n");
    let mut check = desk.command(&["check", "../licences/extension.toml"]);
    let refused = check.output().unwrap();
    assert_eq!(status(&refused), 2, "{refused:?}");
    let said = text(&refused.stderr);
    assert!(said.contains("[2J"), "{said:?}");
    assert!(!said.contains('\u{1b}'), "{said:?}");
}

#[test]
fn a_place_where_the_work_breaks_a_rule_is_shown_and_the_files_of_the_call_stay_where_they_are_wanted()
 {
    let finding =
        r#"{"file":"refund.rs","line":1,"rule":"licence","text":"No licence\u001b[2J is named"}"#;
    let desk = Desk::new(
        &format!(
            "echo \"in $REGION, $YW_RUN, $TOKEN.\" >&2\n\
             printf '%s\\n' '{{\"jsonrpc\":\"2.0\",\"id\":\"1\",\"result\":{{\"outcome\":\"violated\",\
             \"covered\":\"1 file\",\"findings\":[{finding}]}}}}'"
        ),
        "variables = [\"REGION\"]\n",
    );
    write(&desk.at("work"), "draft.rs", "");
    let judged = desk.call(&["--keep", "../kept/first"]);
    assert_eq!(status(&judged), 1);
    let shown = text(&judged.stdout);
    assert!(
        shown.contains("refund.rs:1: No licence [2J is named (licence)\n"),
        "{shown}"
    );
    assert!(shown.contains("It covered: 1 file\n"), "{shown}");
    let beside = text(&judged.stderr);
    assert!(beside.contains("in no commit"), "{beside}");
    assert!(beside.contains("draft.rs"), "{beside}");
    assert!(beside.contains("in eu, r-000000000000, ."), "{beside}");

    let kept = desk.at("kept/first").canonicalize().unwrap();
    assert_eq!(names_in(&kept), ["answer", "errors", "files", "request"]);
    let request = fs::read(kept.join("request")).unwrap();
    let request: Value = serde_json::from_slice(&request).unwrap();
    let asked = &request["params"];
    let head = git(&desk.at("work"), &["rev-parse", "HEAD"]);
    assert_eq!(asked["commit"], head.trim());
    let work = desk.at("work").canonicalize().unwrap();
    assert_eq!(asked["tree"], work.to_str().unwrap());
    let files = asked["files"].as_str().unwrap();
    assert_eq!(files, kept.join("files/names").to_str().unwrap());
    assert_eq!(fs::read(files).unwrap(), b"refund.rs\0");
    assert!(text(&fs::read(kept.join("answer")).unwrap()).contains("violated"));
}

#[test]
fn a_check_of_yw_judges_by_the_settings_of_a_file_and_leaves_nothing_behind() {
    let desk = Desk::new(PASSED, "");
    let settings = desk.at("settings.toml");
    fs::write(&settings, "allow = [\"MIT\"]\nendings = [\".rs\"]\n").unwrap();
    let before = names_in(desk.root.path());
    let settings = settings.to_str().unwrap();
    let call = ["call", "yw.headers", "--settings", settings, "--json"];
    let violated = desk.command(&call).output().unwrap();
    assert_eq!(status(&violated), 1);
    assert_eq!(json(&violated)["findings"][0]["file"], "refund.rs");

    let work = desk.at("work");
    write(
        &work,
        "refund.rs",
        "// SPDX-License-Identifier: MIT\nfn refund() {}\n",
    );
    git(&work, &["commit", "--quiet", "--all", "--message", "MIT"]);
    let passed = desk.command(&call).output().unwrap();
    assert_eq!(status(&passed), 0);
    assert_eq!(json(&passed)["outcome"], "passed");
    assert_eq!(names_in(desk.root.path()), before);
}

#[test]
fn nothing_is_called_when_the_work_the_settings_or_the_terminal_are_not_as_they_have_to_be() {
    let desk = Desk::new(
        PASSED,
        "variables = [\"REGION\"]\n[settings]\nallow = { type = \"texts\" }\n",
    );
    write(&desk.at(""), "full/note", "");
    write(&desk.at(""), "wrong.toml", "allow = true\n");
    write(&desk.at(""), "broken.toml", "\nallow = \n");
    let refuses = |more: &[&str], why: &str| {
        let refused = desk.call(more);
        assert_eq!(status(&refused), 2, "{more:?}");
        let said = text(&refused.stderr);
        assert!(said.contains(why), "{more:?}: {said}");
        assert!(!desk.is_started(), "{more:?}");
    };
    refuses(&["--tree", ".."], "not a git repository");
    refuses(&["--keep", "kept/first"], "lies where the work is done");
    assert!(!desk.at("work/kept").exists());
    refuses(&["--keep", "../full"], "is not empty");
    fs::create_dir(desk.at("work/passing")).unwrap();
    let mut within = desk.command(&["call", "../licences/extension.toml"]);
    let within = within.env("TMPDIR", desk.at("work/passing"));
    let within = within.output().unwrap();
    assert_eq!(status(&within), 2, "{within:?}");
    assert!(text(&within.stderr).contains("set TMPDIR"), "{within:?}");
    refuses(&["--settings", "../wrong.toml"], "a list of texts");
    refuses(&["--settings", "../broken.toml"], "line 2");
    let mut without = desk.command(&["call", "../licences/extension.toml"]);
    let without = without.env("REGION", "").output().unwrap();
    assert_eq!(status(&without), 2);
    assert!(
        text(&without.stderr).contains("the variable REGION"),
        "{without:?}"
    );

    write(&desk.at("work"), "refund.rs", "fn refund() { todo!() }\n");
    refuses(&[], "not committed: refund.rs");
    git(&desk.at("work"), &["add", "--all"]);
    refuses(&[], "not committed: refund.rs");
    git(&desk.at("work"), &["reset", "--quiet", "--hard"]);
    assert_eq!(status(&desk.call(&[])), 0);
    assert!(desk.is_started());
}

#[test]
fn an_extension_that_gives_no_verdict_is_neither_a_passed_check_nor_a_broken_rule() {
    let says = |outcome: &str, told: &str| {
        format!(r#"echo '{{"jsonrpc":"2.0","id":"1","result":{{"outcome":"{outcome}",{told}}}}}'"#)
    };
    for (script, outcome) in [
        (
            says("incomplete", r#""reason":"No lock file.""#),
            "incomplete",
        ),
        (says("broken", r#""reason":"The disk is full.""#), "broken"),
        (says("asks", r#""question":"Is MIT allowed?""#), "asks"),
        ("exit 3".to_owned(), "failed"),
        ("sleep 60".to_owned(), "out_of_time"),
        (
            format!("echo x >> ../work/refund.rs\n{PASSED}"),
            "work_changed",
        ),
    ] {
        let desk = Desk::new(&script, "");
        let judged = desk.call(&["--seconds", "2", "--json"]);
        assert_eq!(status(&judged), 4, "{outcome}");
        assert_eq!(json(&judged)["outcome"], outcome);
    }
}

#[test]
fn a_call_that_its_person_stops_ends_with_what_was_started_for_it() {
    let desk = Desk::new("sleep 60 & echo $! > sleeps\nwait", "");
    let mut command = desk.command(&["call", "../licences/extension.toml", "--json"]);
    let called = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let sleeps = desk.at("licences/sleeps");
    let stopped = stopped_once(called, &sleeps);
    assert_eq!(status(&stopped), 4);
    assert_eq!(json(&stopped)["outcome"], "stopped");
    let pid = fs::read_to_string(&sleeps).unwrap();
    assert!(!is_signalled(&["-0", pid.trim()]), "it still sleeps");
}

/// How `yw` ends when it is asked to, once the program that it `called` has written a line into the file
/// `begun`.
pub(crate) fn stopped_once(called: Child, begun: &Path) -> Output {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !fs::read_to_string(begun).is_ok_and(|line| line.ends_with('\n')) {
        assert!(Instant::now() < deadline, "the program was not started");
        thread::sleep(Duration::from_millis(20));
    }
    assert!(is_signalled(&["-TERM", &called.id().to_string()]));
    called.wait_with_output().unwrap()
}

/// Whether `kill` could do what these `arguments` say.
fn is_signalled(arguments: &[&str]) -> bool {
    let sent = Command::new("/bin/kill").args(arguments).output().unwrap();
    sent.status.success()
}
