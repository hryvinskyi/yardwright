use std::fs;
use std::process::Command;
use std::time::{Duration, Instant};

use super::{Lab, git, lab, text};

#[test]
fn a_resumed_first_push_rechecks_and_reviews_when_its_base_changed() {
    let lab = lab(true);
    git(&lab.api, &["push", "origin", "main"]);
    git(
        &lab.api,
        &["remote", "add", "delivery", lab.remote().to_str().unwrap()],
    );
    let settings = lab.api.join(".git/yw/run.toml");
    let original = fs::read_to_string(&settings).unwrap();
    fs::write(&settings, original.replace("\"main\"", "\"delivery/main\"")).unwrap();
    let item = lab.item(73, "Skip refunds of zero");
    fs::write(lab.bin.join("crash-before-push"), "").unwrap();
    let crashed = lab.yw(&["run", &item]);
    assert!(!crashed.status.success(), "{}", text(&crashed.stdout));
    let key = Lab::key(&crashed);
    let branch = lab.branch(&item);
    assert!(git(&lab.remote(), &["branch", "--list", &branch]).is_empty());
    assert_eq!(lab.calls("review"), 1);
    let old_head = git(&lab.api, &["rev-parse", &branch]);
    let upstream = lab.root.path().join("upstream");
    git(
        lab.root.path(),
        &[
            "clone",
            "-q",
            "--branch",
            "main",
            lab.remote().to_str().unwrap(),
            "upstream",
        ],
    );
    git(
        &upstream,
        &[
            "-c",
            "user.name=Bob",
            "-c",
            "user.email=bob@example.com",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--allow-empty",
            "-m",
            "Move the base",
        ],
    );
    git(&upstream, &["push", "origin", "main"]);
    let new_base = git(&upstream, &["rev-parse", "HEAD"]);
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert!(
        git(&lab.remote(), &["branch", "--list", &branch]).is_empty(),
        "{}",
        text(&resumed.stdout)
    );
    assert_eq!((lab.creates(), lab.calls("review")), (0, 1));
    let checked = lab.yw(&["run", "resume", &key]);
    assert!(
        text(&checked.stdout).contains("waits for you on"),
        "{} {}",
        text(&checked.stdout),
        text(&checked.stderr)
    );
    assert_eq!((lab.creates(), lab.calls("review")), (1, 2));
    let new_head = git(&lab.remote(), &["rev-parse", &branch]);
    assert_ne!(new_head, old_head);
    assert_eq!(
        git(
            &lab.remote(),
            &["merge-base", new_head.trim(), new_base.trim()]
        ),
        new_base
    );
}

#[test]
fn confirmed_permission_refusal_can_retry_creation_without_repeating_agents() {
    let lab = lab(true);
    let item = lab.item(74, "Skip refunds of zero");
    let refusal = lab.bin.join("refuse-create");
    fs::write(&refusal, "").unwrap();
    let denied = lab.yw(&["run", &item]);
    assert!(denied.status.success(), "{}", text(&denied.stderr));
    assert_eq!(lab.creates(), 0);
    let key = Lab::key(&denied);
    fs::remove_file(refusal).unwrap();
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(
        text(&resumed.stdout).contains("waits for you on"),
        "{} {}",
        text(&resumed.stdout),
        text(&resumed.stderr)
    );
    assert_eq!(
        (lab.creates(), lab.calls("implement"), lab.calls("review")),
        (1, 1, 1)
    );
    let calls = fs::read_to_string(lab.bin.join("forge-calls")).unwrap();
    assert_eq!(
        calls
            .lines()
            .filter(|line| *line == "POST repos/acme/api/pulls")
            .count(),
        2
    );
}

#[test]
fn stopping_a_run_ends_an_in_progress_remote_git_read() {
    let lab = lab(true);
    let item = lab.item(75, "Skip refunds of zero");
    fs::write(lab.bin.join("pause-remote-git"), "").unwrap();
    let child = lab.process(&["run", &item]).spawn().unwrap();
    let ready = lab.bin.join("remote-git-started");
    let until = Instant::now() + Duration::from_secs(8);
    while !ready.exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    let signalled = Instant::now();
    assert!(
        Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status()
            .unwrap()
            .success()
    );
    child.wait_with_output().unwrap();
    assert!(ready.exists(), "git did not reach its remote read");
    assert!(
        signalled.elapsed() < Duration::from_secs(2),
        "git was still running after stop"
    );
    assert_eq!(lab.creates(), 0);
}
