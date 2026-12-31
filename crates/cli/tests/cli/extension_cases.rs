//! `yw extension test`: an extension on the cases of its author, as yw itself runs them.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::json;
use tempfile::TempDir;

use crate::extension::stopped_once;
use crate::support::{json, status, text, write, write_program};

/// Passes the work when its token is the one of the cases.
const JUDGE: &str = r#"id=$(sed 's/.*"id":"\([^"]*\)".*/\1/')
outcome='"broken","reason":"Another token"'
if [ "$TOKEN" = made-up ]; then outcome='"passed","covered":"all"'; fi
echo "{\"jsonrpc\":\"2.0\",\"id\":\"$id\",\"result\":{\"outcome\":$outcome}}""#;

/// Passes the work at noon of the last day of January 2026, and fails at every other time.
const AT_NOON: &str = r#"(module
(import "wasi_snapshot_preview1" "clock_time_get" (func $clock (param i32 i64 i32) (result i32)))
(import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))
(memory (export "memory") 1)
(data (i32.const 100) "{\"jsonrpc\":\"2.0\",\"id\":\"case-1\",\"result\":{\"outcome\":\"passed\",\"covered\":\"it\"}}\n")
(func (export "_start")
  (drop (call $clock (i32.const 0) (i64.const 1) (i32.const 0)))
  (if (i64.ne (i64.load (i32.const 0)) (i64.const 1769860800000000000)) (then (unreachable)))
  (i32.store (i32.const 0) (i32.const 100))
  (i32.store (i32.const 4) (i32.const 77))
  (drop (call $write (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 8)))))"#;

/// A person whose git signs every commit, and an extension of theirs.
struct Author {
    root: TempDir,
}

impl Author {
    /// The extension `example.token`, whose manifest says `more`.
    fn new(root: TempDir, more: &str) -> Self {
        let author = Self { root };
        let signs = "[commit]\ngpgsign = true\n[gpg]\nprogram = /usr/bin/false\n";
        write(&author.at("home"), ".gitconfig", signs);
        let manifest = format!(
            "contract = 1\nid = \"example.token\"\nversion = \"2\"\nprotocols = [1]\n\
             operations = [\"check\"]\n{more}"
        );
        write(&author.at("token"), "extension.toml", &manifest);
        author
    }

    fn at(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    /// `yw extension test` with these `arguments`, on a terminal with a token of the person.
    fn tests(&self, arguments: &[&str]) -> Output {
        self.command(arguments).output().unwrap()
    }

    fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_yw"));
        command
            .args(["extension", "test"])
            .args(arguments)
            .current_dir(self.root.path())
            .env_clear()
            .envs([("PATH", "/usr/bin:/bin"), ("TOKEN", "t-1")])
            .env("HOME", self.at("home"))
            .env("TMPDIR", self.root.path());
        command
    }

    /// Puts `cases` beside the manifest.
    fn wants(&self, cases: &str) {
        let cases = format!("contract = 1\n{cases}");
        write(&self.at("token"), "cases.toml", &cases);
    }
}

#[test]
fn an_author_learns_which_of_the_cases_beside_the_manifest_are_not_in_order() {
    let manifest = "program = \"judge\"\nvariables = [\"TOKEN\"]\n";
    let author = Author::new(TempDir::new().unwrap(), manifest);
    write_program(&author.at("token/judge"), JUDGE);
    let right = "[[cases]]\nname = \"The right token\"\noutcome = \"passed\"\n\
                 files = { \"a.rs\" = \"\" }\nvariables = { TOKEN = \"made-up\" }\n";
    let wrong = "[[cases]]\nname = \"A wrong token\"\noutcome = \"passed\"\n\
                 variables = { TOKEN = \"other\" }\n";
    author.wants(right);
    let tested = author.tests(&["token/extension.toml"]);
    assert_eq!(status(&tested), 0, "{tested:?}");
    assert_eq!(
        text(&tested.stdout),
        "The right token: ok\nexample.token 2: 1 of 1 cases in order.\n"
    );

    author.wants(&format!("{right}{wrong}"));
    let tested = author.tests(&["token/extension.toml", "--json"]);
    assert_eq!(status(&tested), 1, "{tested:?}");
    let why = "it answered 'broken' (Another token), and the case wants 'passed'";
    assert_eq!(
        json(&tested),
        json!({
            "extension": "example.token",
            "version": "2",
            "cases": [
                {"name": "The right token", "amiss": []},
                {"name": "A wrong token", "amiss": [{"what": "other_outcome", "text": why}]},
            ],
        })
    );
}

#[test]
fn a_check_of_yw_is_tried_on_the_cases_of_a_file_that_is_named() {
    let author = Author::new(TempDir::new().unwrap(), "program = \"judge\"\n");
    let settings = "settings = { allow = [\"MIT\"], endings = [\".rs\"] }\n";
    author.wants(&format!(
        "[[cases]]\nname = \"One\"\noutcome = \"violated\"\nfiles = {{ \"a.rs\" = \"\" }}\n{settings}"
    ));
    let tested = author.tests(&["yw.headers", "--cases", "token/cases.toml"]);
    assert_eq!(status(&tested), 0, "{tested:?}");

    author.wants("[[cases]]\nname = \"One\"\noutcome = \"fine\"\n");
    for (arguments, why) in [
        (["yw.headers"].as_slice(), "name a file with some"),
        (&["yw.headers", "--cases", "token/cases.toml"], "line 4"),
        (&["yw.headers", "--cases", "none.toml"], "none.toml"),
    ] {
        let refused = author.tests(arguments);
        assert_eq!(status(&refused), 2, "{arguments:?}");
        assert!(text(&refused.stderr).contains(why), "{refused:?}");
    }
}

#[test]
fn a_module_is_tried_at_the_moment_that_its_case_names() {
    // The folder of the system can be on a disk whose files a module is not given.
    let root = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let author = Author::new(root, "module = \"judge.wasm\"\n");
    let module = wat::parse_str(AT_NOON).unwrap();
    fs::write(author.at("token/judge.wasm"), module).unwrap();
    author
        .wants("[[cases]]\nname = \"At noon\"\noutcome = \"passed\"\nnow = 2026-01-31T12:00:00Z\n");
    let tested = author.tests(&["token/extension.toml"]);
    assert_eq!(status(&tested), 0, "{tested:?}");
}

#[test]
fn a_case_changes_nothing_of_what_yw_sets_for_every_extension() {
    let manifest = "program = \"judge\"\nvariables = [\"GIT_SSH_COMMAND\"]\n";
    let author = Author::new(TempDir::new().unwrap(), manifest);
    let judge = JUDGE.replace("\"$TOKEN\" = made-up", "\"$GIT_SSH_COMMAND\" = false");
    write_program(&author.at("token/judge"), &judge);
    author.wants(
        "[[cases]]\nname = \"No remote\"\noutcome = \"passed\"\n\
         variables = { GIT_SSH_COMMAND = \"ssh\" }\n",
    );
    let tested = author.tests(&["token/extension.toml"]);
    assert_eq!(status(&tested), 0, "{tested:?}");
}

#[test]
fn a_test_that_its_person_stops_says_nothing_of_the_extension() {
    let author = Author::new(TempDir::new().unwrap(), "program = \"judge\"\n");
    write_program(&author.at("token/judge"), "echo > begun\nsleep 60");
    author.wants("[[cases]]\nname = \"One\"\noutcome = \"passed\"\n");
    let mut command = author.command(&["token/extension.toml"]);
    let command = command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let stopped = stopped_once(command.spawn().unwrap(), &author.at("token/begun"));
    assert_eq!(status(&stopped), 3, "{stopped:?}");
    assert_eq!(text(&stopped.stdout), "");
    assert!(text(&stopped.stderr).contains("after 0 of 1 cases"));
}
