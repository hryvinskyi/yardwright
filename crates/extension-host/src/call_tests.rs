use std::collections::BTreeMap;
use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Instant;

use tempfile::TempDir;
use yw_extension::{
    CheckAnswer, CheckRequest, Protocol, PublishAnswer, PublishRequest, Settings, Verdict,
};

use super::*;

const ID: &str = "r-1:checks:1";
const PASSED: &str =
    r#"echo '{"jsonrpc":"2.0","id":"r-1:checks:1","result":{"outcome":"passed","covered":"all"}}'"#;

/// A program that is plugged in and does what its script says, and the folder with the work beside it.
struct Plugged {
    root: TempDir,
    environment: Vec<(String, OsString)>,
    stop: AtomicBool,
}

impl Plugged {
    fn new(script: &str) -> Self {
        Self::with_first_line("#!/bin/sh", script)
    }

    fn with_first_line(first: &str, script: &str) -> Self {
        let root = TempDir::new().unwrap();
        for folder in ["work/bin", "plugged", "records", "tools"] {
            fs::create_dir_all(root.path().join(folder)).unwrap();
        }
        let manifest = "contract = 1\nid = \"example.licences\"\nversion = \"1\"\nprotocols = [1]\n\
                        program = \"judge\"\narguments = [\"--serve\"]\noperations = [\"check\", \"publish\"]\n";
        fs::write(root.path().join("plugged/extension.toml"), manifest).unwrap();
        let program = root.path().join("plugged/judge");
        fs::write(&program, format!("{first}\n{script}\n")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        Self {
            root,
            environment: vec![("PATH".to_owned(), "/usr/bin:/bin".into())],
            stop: AtomicBool::new(false),
        }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.root.path().join(path)
    }

    /// Has it do what is in the `request`.
    fn ask<R: Asking>(&self, request: &R, time: Duration) -> Called<R::Answer> {
        let barred = Barred::of([self.at("work")]).unwrap();
        let manifest = self.at("plugged/extension.toml");
        let installed = Installed::found(&manifest, &[R::OPERATION], &barred, None).unwrap();
        let [asked, answer, errors] =
            ["request", "answer", "errors"].map(|name| self.at("records").join(name));
        for file in [&asked, &answer, &errors] {
            File::create(file).unwrap();
        }
        let call = Call {
            environment: &self.environment,
            barred: &barred,
            request: &asked,
            passes: false,
            answer: &answer,
            errors: &errors,
            time,
            grace: Duration::from_millis(200),
            stop: &self.stop,
        };
        installed.ask(ID, request, call)
    }

    fn called_for(&self, time: Duration) -> Called<CheckAnswer> {
        let request = CheckRequest {
            protocol: Protocol::SPOKEN[0],
            check: "licences".into(),
            tree: "/work".into(),
            commit: "0c3b287".into(),
            files: "/files/names".into(),
            settings: Cow::Owned(Settings::new()),
            seconds_left: 90,
            context: Cow::Owned(BTreeMap::new()),
        };
        self.ask(&request, time)
    }

    fn called(&self) -> Called<CheckAnswer> {
        self.called_for(Duration::from_secs(30))
    }

    fn wrote(&self, path: &str) -> String {
        fs::read_to_string(self.at(path)).unwrap()
    }
}

fn is_passed(called: &Called<CheckAnswer>) -> bool {
    matches!(called, Called::Answered(answer) if matches!(answer.verdict, Verdict::Passed { .. }))
}

#[test]
fn a_program_reads_its_request_in_its_own_folder_and_is_given_no_more_than_was_said() {
    let script = format!(
        "cat > ../records/seen\npwd -P > ../records/folder\necho \"$1\" > ../records/argument\n\
         env | sort > ../records/environment\necho Looking >&2\n{PASSED}"
    );
    let mut plugged = Plugged::new(&script);
    let path = [
        plugged.at("work/bin"),
        plugged.at("tools"),
        PathBuf::from("bin"),
        PathBuf::new(),
        plugged.at("gone"),
        PathBuf::from("/usr/bin"),
        PathBuf::from("/bin"),
    ];
    let path = std::env::join_paths(path).unwrap();
    plugged.environment = vec![
        ("PATH".to_owned(), path),
        ("LICENCES_TOKEN".to_owned(), "abc".into()),
    ];

    let called = plugged.called();
    assert!(is_passed(&called), "{called:?}");
    let seen: serde_json::Value = serde_json::from_str(&plugged.wrote("records/seen")).unwrap();
    assert_eq!(
        (&seen["id"], &seen["params"]["check"]),
        (&ID.into(), &"licences".into())
    );
    let folder = plugged.at("plugged").canonicalize().unwrap();
    assert_eq!(
        plugged.wrote("records/folder").trim_end(),
        folder.to_str().unwrap()
    );
    assert_eq!(plugged.wrote("records/argument"), "--serve\n");
    assert_eq!(plugged.wrote("records/errors"), "Looking\n");

    let environment = plugged.wrote("records/environment");
    // The shell sets these itself.
    let own = |line: &&str| {
        !["PWD=", "SHLVL=", "_=", "OLDPWD="]
            .iter()
            .any(|own| line.starts_with(own))
    };
    let given: Vec<&str> = environment.lines().filter(own).collect();
    let tools = plugged.at("tools");
    let path = format!("PATH={}:/usr/bin:/bin", tools.display());
    assert_eq!(given, ["LICENCES_TOKEN=abc", &path]);
}

#[test]
fn a_program_that_is_asked_for_another_operation_answers_in_the_words_of_that_one() {
    let plugged = Plugged::new(
        r#"cat > ../records/seen
echo '{"jsonrpc":"2.0","id":"r-1:checks:1","result":{"outcome":"taken","reference":"deploys/41"}}'"#,
    );
    let request = PublishRequest {
        protocol: Protocol::SPOKEN[0],
        key: "4f1c09ab77de-12",
        recipient: "production",
        candidate: "4f1c09ab77de",
        commit: "0c3b287d1f0a4e5b6c7d8e9f0a1b2c3d4e5f6a7b",
        base: "9e8d7c6b",
        changes: &[],
        repository: "/work/.git",
        settings: &Settings::new(),
        seconds_left: 90,
    };
    let called = plugged.ask(&request, Duration::from_secs(30));
    assert!(
        matches!(
            &called,
            Called::Answered(PublishAnswer::Taken { reference }) if reference == "deploys/41"
        ),
        "{called:?}"
    );
    let seen: serde_json::Value = serde_json::from_str(&plugged.wrote("records/seen")).unwrap();
    assert_eq!(seen["method"], "publish");
}

#[test]
fn a_failure_of_the_program_is_told_without_what_it_printed() {
    let long = format!("head -c 1048577 /dev/zero | tr '\\0' ' '\n{PASSED}");
    for (script, words) in [
        ("echo secret; exit 0".to_owned(), "its answer is not JSON"),
        (
            format!("{PASSED}\nexit 3"),
            "it ended with a failure (exit status: 3)",
        ),
        (
            format!("{PASSED}\nkill -9 $$"),
            "it ended with a failure (signal: 9 (SIGKILL))",
        ),
        // Only of a host does it say something else.
        (
            format!("exit {UNKNOWN_CALL}"),
            "it ended with a failure (exit status: 70)",
        ),
        (long, "its answer is longer than 1024 KiB"),
    ] {
        let called = Plugged::new(&script).called();
        let Called::Failed(fault) = called else {
            panic!("{script}: {called:?}");
        };
        assert_eq!(fault.to_string(), words);
    }
    let called = Plugged::with_first_line("#!/no/such/shell", PASSED).called();
    assert!(
        matches!(called, Called::Failed(Fault::NotRun(_))),
        "{called:?}"
    );
}

#[test]
fn a_program_whose_time_is_up_or_that_is_stopped_ends_with_what_it_started() {
    let script = "sh -c 'sleep 2; echo late > ../records/late' &\nsleep 60";
    let plugged = Plugged::new(script);
    let started = Instant::now();
    let called = plugged.called_for(Duration::from_millis(500));
    assert!(matches!(called, Called::OutOfTime), "{called:?}");
    let stopped = Plugged::new(script);
    let called = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(500));
            stopped.stop.store(true, Ordering::Relaxed);
        });
        stopped.called()
    });
    assert!(matches!(called, Called::Stopped), "{called:?}");
    assert!(started.elapsed() < Duration::from_secs(20));

    std::thread::sleep(Duration::from_secs(3));
    assert!(!plugged.at("records/late").exists());
    assert!(!stopped.at("records/late").exists());
}

#[test]
fn a_program_is_not_started_once_its_time_is_up_or_it_was_stopped() {
    let plugged = Plugged::new(&format!("echo here > ../records/started\n{PASSED}"));
    let called = plugged.called_for(Duration::ZERO);
    assert!(matches!(called, Called::OutOfTime), "{called:?}");
    plugged.stop.store(true, Ordering::Relaxed);
    let called = plugged.called();
    assert!(matches!(called, Called::Stopped), "{called:?}");
    assert!(!plugged.at("records/started").exists());
}

#[test]
fn what_a_program_leaves_in_its_process_group_neither_holds_up_its_answer_nor_lives_on() {
    let plugged = Plugged::new(&format!(
        "sh -c 'sleep 2; echo late > ../records/late; sleep 60' &\n{PASSED}"
    ));
    let started = Instant::now();
    let called = plugged.called();
    assert!(is_passed(&called), "{called:?}");
    assert!(started.elapsed() < Duration::from_secs(20));
    std::thread::sleep(Duration::from_secs(3));
    assert!(!plugged.at("records/late").exists());
}
