//! `yw extension-host`: what yw does itself of a call of an extension, when nobody watches it.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use sha2::{Digest as _, Sha256};
use tempfile::TempDir;
use yw_extension::{
    Asking as _, CheckRequest, LONGEST_ANSWER, Protocol, Setting, Settings, Verdict,
};
use yw_extension_host::{Hosted, HostedModule, UNKNOWN_CALL};

use crate::support::{status, text};

/// Prints its variables, as WASI gives them.
const TELLS_VARIABLES: &str = r#"(module
(import "wasi_snapshot_preview1" "environ_sizes_get" (func $sizes (param i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "environ_get" (func $get (param i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))
(memory (export "memory") 1)
(func (export "_start")
  (drop (call $sizes (i32.const 0) (i32.const 4)))
  (drop (call $get (i32.const 1024) (i32.const 4096)))
  (i32.store (i32.const 8) (i32.const 4096))
  (i32.store (i32.const 12) (i32.load (i32.const 4)))
  (drop (call $write (i32.const 1) (i32.const 8) (i32.const 1) (i32.const 16)))))"#;

const ENDLESS: &str = r#"(module (memory (export "memory") 1)
(func (export "_start") (loop $again (br $again))))"#;

/// Prints 4096 bytes again and again, until it cannot.
const PRINTS: &str = r#"(module
(import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))
(memory (export "memory") 1)
(func (export "_start")
  (i32.store (i32.const 0) (i32.const 4096))
  (i32.store (i32.const 4) (i32.const 4096))
  (loop $again
    (br_if $again
      (i32.eqz (call $write (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 8)))))))"#;

/// Ends with the status by which yw tells that it does not know a call.
const ENDS_WITH_70: &str = r#"(module
(import "wasi_snapshot_preview1" "proc_exit" (func $exit (param i32)))
(memory (export "memory") 1)
(func (export "_start") (call $exit (i32.const 70))))"#;

/// A module with this `text`, plugged in below the folder `root`, that asks for the variable `REGION`.
fn module(root: &Path, text: &str, seconds: u64) -> Hosted {
    let file = root.join("judge.wasm");
    let bytes = wat::parse_str(text).unwrap();
    fs::write(&file, &bytes).unwrap();
    let digest = Sha256::digest(&bytes);
    Hosted::Module(HostedModule {
        file,
        sha256: digest.iter().map(|byte| format!("{byte:02x}")).collect(),
        arguments: Vec::new(),
        reads: Vec::new(),
        variables: vec!["REGION".to_owned()],
        memory_mib: 1,
        now: None,
        seconds,
    })
}

/// How yw ends for the call in the `word`, with the request in the file `asked`, on a terminal with these
/// `variables` beside its home and its path.
fn host(word: &str, asked: Stdio, variables: &[(&str, &str)]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_yw"))
        .args(["extension-host", word])
        .env_clear()
        .envs([("HOME", "/home/alice"), ("PATH", "/usr/bin:/bin")])
        .envs(variables.iter().copied())
        .stdin(asked)
        .output()
        .unwrap()
}

fn word(hosted: &Hosted) -> String {
    serde_json::to_string(hosted).unwrap()
}

#[test]
fn a_module_gets_the_variables_that_it_names_and_no_other() {
    let root = TempDir::new().unwrap();
    let call = word(&module(root.path(), TELLS_VARIABLES, 60));
    let told = host(&call, Stdio::null(), &[("REGION", "eu"), ("TOKEN", "t-1")]);
    assert_eq!(status(&told), 0, "{told:?}");
    assert_eq!(text(&told.stdout), "REGION=eu\0");

    let refused = host(&call, Stdio::null(), &[]);
    assert_eq!(status(&refused), 1, "{refused:?}");
    assert_eq!(text(&refused.stdout), "");
    assert!(text(&refused.stderr).contains("REGION"), "{refused:?}");
}

#[test]
fn a_module_that_does_not_end_is_ended_when_its_time_is_over_though_nobody_waits_for_it() {
    let root = TempDir::new().unwrap();
    let started = Instant::now();
    let call = word(&module(root.path(), ENDLESS, 1));
    let ended = host(&call, Stdio::null(), &[("REGION", "eu")]);
    assert_eq!(status(&ended), 1, "{ended:?}");
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_module_that_ends_as_yw_does_for_an_unknown_call_is_not_taken_for_that() {
    let root = TempDir::new().unwrap();
    let call = word(&module(root.path(), ENDS_WITH_70, 60));
    let ended = host(&call, Stdio::null(), &[("REGION", "eu")]);
    assert_eq!(status(&ended), 1, "{ended:?}");
    assert!(text(&ended.stderr).contains("the status 70"), "{ended:?}");
}

#[test]
fn of_an_answer_without_end_one_byte_more_is_printed_than_an_answer_may_have() {
    let root = TempDir::new().unwrap();
    let call = word(&module(root.path(), PRINTS, 60));
    let printed = host(&call, Stdio::null(), &[("REGION", "eu")]);
    assert_eq!(printed.stdout.len(), LONGEST_ANSWER + 1);
}

#[test]
fn a_check_that_is_built_in_answers_by_the_version_that_was_found_and_by_no_other() {
    let root = TempDir::new().unwrap();
    fs::write(
        root.path().join("a.rs"),
        "// SPDX-License-Identifier: MIT\n",
    )
    .unwrap();
    fs::write(root.path().join("files"), "a.rs\0").unwrap();
    let at = |name: &str| root.path().join(name).to_str().unwrap().to_owned();
    let texts = |text: &str| Setting::Texts(vec![text.to_owned()]);
    let settings = [("allow", "MIT"), ("endings", ".rs")];
    let settings = settings.map(|(name, text)| (name.to_owned(), texts(text)));
    let request = CheckRequest {
        protocol: Protocol::SPOKEN[0],
        check: "licences".into(),
        tree: at("").into(),
        commit: "0c3b287".into(),
        files: at("files").into(),
        settings: Cow::Owned(Settings::from(settings)),
        seconds_left: 60,
        context: Cow::Owned(BTreeMap::new()),
    };
    fs::write(root.path().join("request"), request.line("7").unwrap()).unwrap();
    let asked = |word: &str| {
        let request = fs::File::open(root.path().join("request")).unwrap();
        host(word, request.into(), &[])
    };
    let by = |id: &str, version: &str| {
        word(&Hosted::BuiltIn {
            id: id.to_owned().try_into().unwrap(),
            version: version.to_owned().try_into().unwrap(),
            seconds: 60,
        })
    };

    let judged = asked(&by("yw.headers", yw_check_headers::VERSION));
    assert_eq!(status(&judged), 0, "{judged:?}");
    let answer = CheckRequest::read("7", &judged.stdout).unwrap();
    assert!(
        matches!(answer.verdict, Verdict::Passed { .. }),
        "{answer:?}"
    );
    for other in [
        by("yw.headers", "0.0.1"),
        by("yw.nothing", yw_check_headers::VERSION),
        r#"{"service":{"seconds":60}}"#.to_owned(),
    ] {
        let refused = asked(&other);
        assert_eq!(
            status(&refused),
            i32::from(UNKNOWN_CALL),
            "{other}: {refused:?}"
        );
        assert_eq!(text(&refused.stdout), "", "{other}");
        assert!(
            text(&refused.stderr).contains("This version of yw"),
            "{refused:?}"
        );
    }
}
