use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::thread;

use yw_client::private_file::Principal;
use yw_domain::run::RunReason;
use yw_run::Step;

use super::*;
use crate::commands::run::sample::record;

/// A run in `dir` that is over, and a stand-in for yw which notes that it was begun and ends once a file
/// `may-end` is there.
fn over(dir: &Path) -> (Runs, RunKey) {
    let program = dir.join("yw");
    let script = "#!/bin/sh\necho \"$*\" >> begun\nuntil test -e may-end; do sleep 0.02; done\n";
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let runs = Runs::new(dir.join("runs"), Principal::from_env(&|_| None), program);
    let run = RunKey::parse("r-0123456789ab").unwrap();
    let mut record = record(vec![Step::Stopped], true);
    record.checkout = dir.to_owned();
    fs::create_dir_all(runs.journal(&run).records()).unwrap();
    runs.journal(&run).write(&record).unwrap();
    (runs, run)
}

fn begun(dir: &Path) -> Vec<String> {
    let begun = fs::read_to_string(dir.join("begun")).unwrap_or_default();
    begun.lines().map(str::to_owned).collect()
}

fn commit() -> CommitSha {
    CommitSha::parse(&"a".repeat(40)).unwrap()
}

fn kept() -> WorkDeletion {
    WorkDeletion::Kept {
        why: RunReason::parse("The tree holds changes.").unwrap(),
    }
}

/// What a process that was to delete the work wrote down `ago`.
fn note(agreed: Option<CommitSha>, ago: Duration) -> Deletion {
    Deletion {
        agreed,
        ended_at: OffsetDateTime::now_utc() - ago,
        became: kept(),
        uncleaned: None,
    }
}

/// Waits until the process that was begun ended, and answers what is told of it on the terminal.
fn ended(dir: &Path, deletions: &mut Deletions, runs: &Runs) -> DeletionNews {
    fs::write(dir.join("may-end"), "").unwrap();
    loop {
        if let Some((_, news)) = deletions.news(runs).pop() {
            return news;
        }
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn one_process_deletes_the_work_however_often_that_is_asked_and_what_came_of_it_is_answered_once() {
    let dir = tempfile::tempdir().unwrap();
    let (runs, run) = over(dir.path());
    let mut deletions = Deletions::new(dir.path().join("printed"));
    for _ in 0..3 {
        let stands = deletions.asked(&run, Some(&commit()), &runs);
        assert_eq!(stands, WorkDeletion::Deleting);
    }
    runs.journal(&run)
        .write_deletion(Some(&note(Some(commit()), Duration::ZERO)))
        .unwrap();
    ended(dir.path(), &mut deletions, &runs);
    let asks = format!("run delete {run} --with-commits {} --noted", commit());
    assert_eq!(begun(dir.path()), [asks]);
    assert_eq!(deletions.asked(&run, Some(&commit()), &runs), kept());

    // Whoever asks again mended what was in the way.
    let again = deletions.asked(&run, Some(&commit()), &runs);
    assert_eq!(again, WorkDeletion::Deleting);
    ended(dir.path(), &mut deletions, &runs);
    assert_eq!(begun(dir.path()).len(), 2);
}

#[test]
fn a_process_that_ended_without_a_word_deleted_not_all() {
    let dir = tempfile::tempdir().unwrap();
    let (runs, run) = over(dir.path());
    let mut deletions = Deletions::new(dir.path().join("printed"));
    deletions.asked(&run, None, &runs);
    assert!(ended(dir.path(), &mut deletions, &runs).failed.is_some());
    let WorkDeletion::Kept { why } = deletions.asked(&run, None, &runs) else {
        panic!("it is told as done, or begun again without end");
    };
    assert!(why.as_str().contains("ended before"), "{}", why.as_str());
}

#[test]
fn a_listener_answers_for_the_process_that_the_one_before_it_began() {
    let minute = Duration::from_secs(60);
    for (noted, answer) in [
        (note(None, minute / 2), kept()),
        (note(None, minute * 2), WorkDeletion::Deleting),
        (note(Some(commit()), minute / 2), WorkDeletion::Deleting),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (runs, run) = over(dir.path());
        fs::write(dir.path().join("may-end"), "").unwrap();
        runs.journal(&run).write_deletion(Some(&noted)).unwrap();
        let mut deletions = Deletions::new(dir.path().join("printed"));
        assert_eq!(deletions.asked(&run, None, &runs), answer, "{noted:?}");
    }

    let dir = tempfile::tempdir().unwrap();
    let (runs, run) = over(dir.path());
    let _hold = runs.journal(&run).hold_deletion().unwrap().unwrap();
    let mut deletions = Deletions::new(dir.path().join("printed"));
    let stands = deletions.asked(&run, None, &runs);
    assert_eq!(stands, WorkDeletion::Deleting);
    assert!(deletions.begun.is_empty(), "a second one is at it");
}
