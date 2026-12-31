use yw_code_graph::ports::Sees;
use yw_code_model::adapter::Operation;

use super::parse;

/// An absolute path, which begins with the letter of a disk on Windows.
const PROGRAM: &str = if cfg!(windows) {
    "program = \"C:/opt/reader\""
} else {
    "program = \"/opt/reader\""
};

/// An entry that is right, with these lines beside it. A line replaces the one with the same key.
fn entry(lines: &[&str]) -> String {
    let digest = format!("sha256 = \"{}\"", "a".repeat(64));
    let right = [
        "id = \"reader\"",
        PROGRAM,
        &digest,
        "version = \"1.2\"",
        "languages = [\"php\"]",
        "operations = [\"definition\"]",
    ];
    let key = |line: &str| line.split(' ').next().unwrap().to_owned();
    let kept = right
        .into_iter()
        .filter(|line| !lines.iter().any(|other| key(other) == key(line)));
    let kept: Vec<_> = kept.chain(lines.iter().copied()).collect();
    format!("[[adapter]]\n{}\n", kept.join("\n"))
}

#[test]
fn an_entry_says_what_the_program_is_used_for() {
    let entries = parse(&entry(&[])).unwrap();
    let [reader] = entries.as_slice() else {
        panic!("one entry")
    };
    let program = reader.as_program();
    assert_eq!(program.program.id().as_str(), "reader");
    assert_eq!(program.program.version(), "1.2");
    assert_eq!(program.sees, Sees::TheView);
    assert!(program.operations.contains(&Operation::Definition));
    assert_eq!((reader.timeout.as_secs(), reader.start.as_secs()), (10, 60));

    let server = parse(&entry(&["kind = \"language-server\""])).unwrap();
    assert_eq!(server[0].as_program().sees, Sees::TheDisk);
    assert!(!server[0].trust_checkout);
}

#[test]
fn what_decides_what_a_program_states_makes_it_another_program() {
    let server = "kind = \"language-server\"";
    let (with, without) = (
        "initialization = { macros = true }",
        "initialization = { macros = false }",
    );
    let rows: [(&[&str], &[&str], bool); 4] = [
        (&[server], &[server, without], false),
        (&[server, with], &[server, without], false),
        (&[], &[server], false),
        // How long it may take changes nothing of what it states.
        (&[server], &[server, "timeout_ms = 700"], true),
    ];
    for (before, after, is_same) in rows {
        let [one, other] = [before, after].map(|lines| {
            let entries = parse(&entry(lines)).unwrap();
            entries[0].as_program().program
        });
        assert_eq!(one == other, is_same, "{before:?} and {after:?}");
    }
}

#[test]
fn an_entry_that_could_do_other_than_it_says_is_refused_with_the_reason() {
    let server = "kind = \"language-server\"";
    let rows: [(&[&str], &str); 18] = [
        (&["shell = true"], "shell"),
        (&["version = \"\""], "version"),
        (&["sha256 = \"abc\""], "sha256"),
        (&["program = \"reader\""], "absolute"),
        (&["languages = []"], "languages"),
        (&["operations = []"], "operations"),
        (&["operations = [\"dream\"]"], "dream"),
        (&["languages = [\"text\"]"], "text"),
        // Nobody would know which files these are.
        (
            &["languages = [\"toy\"]", "operations = [\"facts\"]"],
            "endings",
        ),
        // One list of endings cannot be parted among two languages.
        (
            &[
                "languages = [\"toy\", \"other\"]",
                "operations = [\"facts\"]",
                "endings = [\"toy\"]",
            ],
            "one language",
        ),
        (&["environment = [\"YW_TOKEN\"]"], "YW_TOKEN"),
        (&["environment = [\"DIBS_TOKEN\"]"], "DIBS_TOKEN"),
        (&["environment = [\"A=B\"]"], "A=B"),
        (&[server, "operations = [\"facts\"]"], "facts"),
        (&[server, "operations = [\"consumers\"]"], "consumers"),
        (&[server, "operations = [\"overview\"]"], "overview"),
        // What it says of references is confirmed by what it says of each.
        (&[server, "operations = [\"references\"]"], "definition"),
        (&["timeout_ms = 0"], "timeout_ms"),
    ];
    for (lines, reason) in rows {
        let refused = parse(&entry(lines)).unwrap_err();
        assert!(refused.contains(reason), "{lines:?}: {refused}");
    }
    let without = entry(&[]).replace("version = \"1.2\"\n", "");
    let refused = parse(&without).unwrap_err();
    assert!(refused.contains("version"), "{refused}");
}

#[test]
fn two_programs_for_one_thing_need_a_choice_and_both_are_named() {
    let other = |more: &[&str]| entry(&[&["id = \"other\""], more].concat());
    let preferred = entry(&["prefer = true"]);
    for (text, is_taken) in [
        (entry(&[]) + &other(&[]), false),
        (preferred.clone() + &other(&[]), true),
        (preferred + &other(&["prefer = true"]), false),
        (entry(&[]) + &other(&["languages = [\"rust\"]"]), true),
        (entry(&[]) + &other(&["operations = [\"overview\"]"]), true),
    ] {
        match parse(&text) {
            Ok(_) => assert!(is_taken, "{text}"),
            Err(refused) => {
                assert!(!is_taken, "{refused}");
                for part in ["reader", "other", "definition", "php", "prefer = true"] {
                    assert!(refused.contains(part), "{part}: {refused}");
                }
            }
        }
    }
    let twice = parse(&(entry(&[]) + &entry(&["languages = [\"rust\"]"]))).unwrap_err();
    assert!(twice.contains("reader"), "{twice}");
}
