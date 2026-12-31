use std::fs;
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use super::Objects;
use crate::error::Error;

/// So many that neither the questions nor the answers fit into a pipe.
const MANY: usize = 20_000;

/// How long all of them may take. A process that waits for ever fails the test and does not hold it.
const WITHIN: Duration = Duration::from_secs(60);

#[test]
fn the_sizes_of_many_objects_end_with_an_error_when_the_first_one_is_missing() {
    let temp = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let mut git = Command::new("git");
        let out = git.current_dir(temp.path()).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    git(&["init", "-q"]);
    fs::write(temp.path().join("a.rs"), "fn a() {}\n").unwrap();
    let there = git(&["hash-object", "-w", "a.rs"]);
    let objects = Objects::new(temp.path());
    let (tell, told) = mpsc::channel();
    // Nobody waits for this thread, so that one which never ends goes with the test program.
    thread::spawn(move || {
        let missing = "1".repeat(40);
        let mut names = vec![there.as_str(); MANY];
        let whole = objects.sizes(&names);
        names[0] = &missing;
        tell.send((whole, objects.sizes(&names))).unwrap();
    });
    let (whole, broken) = told
        .recv_timeout(WITHIN)
        .expect("Git and its reader wait for each other");
    assert_eq!(whole.unwrap(), vec![10; MANY]);
    assert!(matches!(broken, Err(Error::ObjectMissing)), "{broken:?}");
}
