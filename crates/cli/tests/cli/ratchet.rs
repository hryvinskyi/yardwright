//! `yw ratchet`: what a check or a build learns of a change from its exit status and its answer.

use std::process::{Command, Output};

use crate::support::{git, json, status, text, write};

#[test]
fn a_change_that_raises_a_count_is_refused_with_the_place_and_one_that_does_not_passes() {
    let place = tempfile::tempdir().unwrap();
    let here = place.path();
    let ratchet = |args: &[&str]| -> Output {
        // Nobody is signed in, and no server answers.
        let mut yw = Command::new(env!("CARGO_BIN_EXE_yw"));
        yw.current_dir(here).env("HOME", here).arg("ratchet");
        yw.args(args).output().unwrap()
    };
    git(here, &["init", "--quiet", "--initial-branch=main"]);
    git(here, &["config", "user.name", "Bob"]);
    git(here, &["config", "user.email", "bob@example.com"]);
    write(
        here,
        ".yw-ratchet.toml",
        "[[count]]\nname = 'silenced'\nfiles = ['*.rs']\nmatch = 'allow'\ninstead = 'fix it'\n",
    );
    write(here, "a.rs", "\n");
    git(here, &["add", "--all"]);
    git(here, &["commit", "--quiet", "--message", "begin"]);

    let unchanged = ratchet(&["--base", "main"]);
    assert_eq!(status(&unchanged), 0, "{unchanged:?}");

    write(here, "a.rs", "allow allow\n");
    let raised = ratchet(&["--base", "main"]);
    assert_eq!(status(&raised), 1);
    let shown = text(&raised.stdout);
    assert!(shown.contains("silenced: 2 more"), "{shown}");
    assert!(shown.contains("a.rs: 0 to 2"), "{shown}");
    assert!(shown.contains("fix it"), "{shown}");
    let raised = ratchet(&["--base", "main", "--json"]);
    assert_eq!(status(&raised), 1);
    assert_eq!(json(&raised)["counts"][0]["change"], 2);

    let nowhere = ratchet(&[]);
    assert_eq!(status(&nowhere), 2);
    assert!(text(&nowhere.stderr).contains("--base"), "{nowhere:?}");
}
