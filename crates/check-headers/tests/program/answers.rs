use std::fs;
use std::io::Write as _;
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use tempfile::TempDir;

/// What the program answers about work with these `files`.
fn judged(files: &[(&str, &str)]) -> Value {
    let bench = TempDir::new().unwrap();
    let (tree, list) = (bench.path().join("work"), bench.path().join("names"));
    fs::create_dir(&tree).unwrap();
    for (name, content) in files {
        fs::write(tree.join(name), content).unwrap();
    }
    let names: String = files.iter().map(|(name, _)| format!("{name}\0")).collect();
    fs::write(&list, names).unwrap();
    let asked = json!({ "jsonrpc": "2.0", "id": "7", "method": "check", "params": {
        "protocol": 1, "check": "licences", "tree": tree, "commit": "0c3b287", "files": list,
        "settings": { "allow": ["MIT", "0BSD"], "endings": [".rs", ".php"] },
        "seconds_left": 90, "context": {},
    } });

    let mut program = Command::new(env!("CARGO_BIN_EXE_yw-check-headers"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = program.stdin.take().unwrap();
    writeln!(input, "{asked}").unwrap();
    drop(input);
    let out = program.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(answer["id"], "7");
    answer["result"].clone()
}

#[test]
fn each_file_that_names_no_allowed_licence_in_its_first_ten_lines_is_found() {
    let mark = "SPDX-License-Identifier:";
    let late = format!("{}// {mark} MIT\n", "\n".repeat(10));
    let last = format!("{}// {mark} MIT\n", "\n".repeat(9));
    let other = format!("<?php\n// {mark} GPL-3.0-only\n");
    let allowed = "Allowed: MIT, 0BSD.";
    assert_eq!(
        judged(&[
            ("last.rs", &last),
            ("late.rs", &late),
            ("notes.txt", ""),
            ("other.php", &other),
        ]),
        json!({
            "outcome": "violated",
            "covered": "files that end with .rs, .php: 3",
            "findings": [
                {
                    "file": "late.rs",
                    "rule": "licence-header",
                    "text": format!("The first 10 lines name no licence. {allowed}"),
                },
                {
                    "file": "other.php",
                    "line": 2,
                    "rule": "licence-header",
                    "text": format!("The licence 'GPL-3.0-only' is not allowed. {allowed}"),
                },
            ],
        })
    );
    let passed = json!({ "outcome": "passed", "covered": "files that end with .rs, .php: 1" });
    assert_eq!(judged(&[("last.rs", &last)]), passed);
}

#[test]
fn work_without_a_file_to_look_at_does_not_pass() {
    let reason = "No file of the work ends with what is set as 'endings': .rs, .php.";
    assert_eq!(
        judged(&[("notes.txt", "")]),
        json!({ "outcome": "incomplete", "reason": reason })
    );
}
