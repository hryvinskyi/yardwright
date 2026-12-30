//! A run that its person has go back to an earlier turn of its agent, or to before such a return.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use yw_domain::run::RunState;
use yw_domain::run::drift::ToldDrift;
use yw_domain::run::sessions::WhyPutOff;
use yw_domain::run::step::RunStepBody;
use yw_domain::run::turns::{FilesWentBack, TurnNumber};

use super::super::run_reports::kept;
use super::super::{Lab, before_git, git, text, tree};
use super::told_again::{prompt, resume, sessions_of};
use super::went_apart::{branch_gets, by_hand, drift, release_begins};
use super::{key_of_the_run, mended_on_the_base, published, tell_of_the_button, waiting, watched};

fn told(lab: &Lab, key: &str, words: &[&str]) {
    let told = lab.yw(&[&["run", "tell", key], words].concat());
    assert!(told.status.success(), "{}", text(&told.stderr));
}

/// What `file` holds on the pull request of `item`.
fn shows(lab: &Lab, item: &str, file: &str) -> String {
    let head = published(lab, item);
    git(&lab.remote(), &["show", &format!("{head}:{file}")])
}

fn args(lab: &Lab, call: u32) -> String {
    fs::read_to_string(lab.bin.join(format!("implement-args-{call}"))).unwrap()
}

/// Has git write no commit while the file `full` is there, and that file gone after the first try.
fn fails_to_commit_while(full: &Path) -> String {
    format!(
        "if [ \"$3\" = commit-tree ] && [ -f '{0}' ]; then rm '{0}'; echo 'no space left' >&2; exit 128; fi\n",
        full.display()
    )
}

/// The run of a new item `number`, whose pull request waits and which is still to go back to its first turn with
/// the files, as git failed at that: its item and its key.
fn whose_return_failed(lab: &Lab, number: u32) -> (String, String) {
    let item = lab.item(number, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    tell_of_the_button(lab, &key);
    resume(lab, &key);
    let second = published(lab, &item);
    let full = lab.bin.join("full");
    fs::write(&full, "").unwrap();
    before_git(lab, &fails_to_commit_while(&full));
    told(lab, &key, &["Only the label.", "--back-to", "1", "--files"]);
    let failed = resume(lab, &key);
    assert!(failed.contains("its work failed"), "{failed}");
    assert_eq!(published(lab, &item), second);
    (item, key)
}

/// What the status of the runs prints.
fn status(lab: &Lab) -> String {
    text(&lab.yw(&["run", "status"]).stdout)
}

/// What became of the files in each return of the run, and the turns that its steps name.
fn steps_of(lab: &Lab, key: &str) -> (Vec<FilesWentBack>, Vec<u32>) {
    let steps = lab.server.run_steps(&lab.alice, key).unwrap();
    let turns = steps.iter().filter_map(|step| step.turn);
    let turns = turns.map(TurnNumber::get).collect();
    let went = steps.iter().filter_map(|step| {
        if let RunStepBody::WentBack { files, .. } = &step.body {
            Some(*files)
        } else {
            None
        }
    });
    (went.collect(), turns)
}

#[test]
fn a_pull_request_that_waits_gets_the_work_from_an_earlier_turn_on_and_the_way_back_leads_to_the_rest()
 {
    let lab = watched("", "");
    let item = lab.item(130, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    tell_of_the_button(&lab, &key);
    resume(&lab, &key);
    let second = published(&lab, &item);

    fs::write(
        lab.bin.join("does-3"),
        "echo 'fn label() {}' >> refund.rs\n",
    )
    .unwrap();
    told(
        &lab,
        &key,
        &["Only the label.", "--back-to", "1", "--files"],
    );
    resume(&lab, &key);
    let label = "fn refund() { skip_zero() }\nfn label() {}\n";
    assert_eq!(shows(&lab, &item, "refund.rs"), label);
    let third = published(&lab, &item);
    git(
        &lab.remote(),
        &["merge-base", "--is-ancestor", &second, &third],
    );
    let heard = prompt(&lab, 3);
    assert!(heard.contains("Only the label."), "{heard}");
    assert!(!heard.contains("Keep the old button."), "{heard}");
    assert!(
        !args(&lab, 3).contains("--resume"),
        "what came after is in it"
    );
    assert_eq!(sessions_of(&lab, &item, &key), (2, 2, None));

    let log = text(&lab.yw(&["run", "log", &key]).stdout);
    assert!(
        log.contains("to the end of turn 1, with the files"),
        "{log}"
    );
    fs::write(lab.bin.join("does-4"), "echo 'fn more() {}' >> refund.rs\n").unwrap();
    told(
        &lab,
        &key,
        &["The button after all.", "--back-before", "1", "--files"],
    );
    resume(&lab, &key);
    let button = "fn refund() { skip_zero(); keep_button() }\nfn more() {}\n";
    assert_eq!(shows(&lab, &item, "refund.rs"), button);
    assert!(args(&lab, 4).contains("--resume s-1"), "its talk goes on");
    assert_eq!(sessions_of(&lab, &item, &key), (1, 2, None));
    let brought = vec![FilesWentBack::Brought; 2];
    assert_eq!(steps_of(&lab, &key), (brought, vec![1, 2, 3, 4]));
    assert_eq!(lab.creates(), 1);
}

#[test]
fn a_run_between_two_pieces_of_its_work_goes_back_once_the_file_in_the_way_that_it_names_is_gone() {
    let lab = watched("", "");
    let first = "echo 'fn refund() { skip_zero() }' > refund.rs; echo one > note.rs\n";
    fs::write(lab.bin.join("does-1"), first).unwrap();
    fs::write(lab.bin.join("does-2"), "rm note.rs\n").unwrap();
    fs::write(lab.bin.join("does-3"), "echo three > other.rs\n").unwrap();
    let item = lab.item(131, "Skip refunds of zero");
    let run = waiting(&lab, &item);
    let key = key_of_the_run(&lab);
    let until = |what: &str, is_so: &dyn Fn() -> bool| {
        let started = Instant::now();
        while !is_so() {
            assert!(started.elapsed() < Duration::from_secs(60), "never {what}");
            thread::sleep(Duration::from_millis(50));
        }
    };
    let first = published(&lab, &item);
    told(&lab, &key, &["Drop the note."]);
    until("published", &|| published(&lab, &item) != first);
    until("waiting for the checks again", &|| {
        kept(&lab, &item, &key).standing.state == RunState::WaitingForCi
    });
    let mine = tree(&lab, &key).join("note.rs");
    fs::write(&mine, "mine\n").unwrap();
    told(&lab, &key, &["Keep the note.", "--back-to", "1", "--files"]);
    let why = || sessions_of(&lab, &item, &key).2.map(|put_off| put_off.why);
    until("put off", &|| why() == Some(WhyPutOff::FileInTheWay));
    assert_eq!(fs::read_to_string(&mine).unwrap(), "mine\n");
    assert_eq!(lab.calls("implement"), 2);
    let log = text(&lab.yw(&["run", "log", &key]).stdout);
    let named = |line: &&str| line.contains(" left_waiting ") && line.contains("note.rs");
    assert_eq!(log.lines().filter(named).count(), 1, "{log}");

    fs::remove_file(&mine).unwrap();
    until("gone back", &|| lab.calls("implement") == 3);
    fs::remove_file(lab.bin.join("ci-slow")).unwrap();
    let ran = run.wait_with_output().unwrap();
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let out = text(&ran.stdout);
    assert_eq!(out.matches("note.rs").count(), 1, "it is named once: {out}");
    assert_eq!(shows(&lab, &item, "note.rs"), "one\n");
    assert_eq!(shows(&lab, &item, "other.rs"), "three\n");
    assert_eq!(why(), None);
}

#[test]
fn files_from_before_the_forge_brought_the_base_in_do_not_come_back_and_the_words_wait() {
    let (lab, item, key) = mended_on_the_base(132);
    resume(&lab, &key);
    let merge = published(&lab, &item);
    told(
        &lab,
        &key,
        &["Try it by hand.", "--back-to", "1", "--files"],
    );
    let resumed = lab.yw(&["run", "resume", &key]);
    let why = text(&resumed.stderr);
    assert!(!resumed.status.success(), "{why}");
    assert!(why.contains("work of others came into the branch"), "{why}");
    let (_, _, put_off) = sessions_of(&lab, &item, &key);
    let why = put_off.map(|put_off| put_off.why);
    assert_eq!(why, Some(WhyPutOff::OthersCameIn));
    assert_eq!(published(&lab, &item), merge);
    assert_eq!(lab.calls("implement"), 1);
    assert!(!tree(&lab, &key).exists());

    let without = ["Try it by hand.", "--instead", "--back-to", "1"];
    told(&lab, &key, &without);
    resume(&lab, &key);
    assert!(prompt(&lab, 2).contains("Try it by hand."));
    assert_eq!(steps_of(&lab, &key).0, [FilesWentBack::Kept]);
    git(
        &lab.remote(),
        &[
            "merge-base",
            "--is-ancestor",
            &merge,
            &published(&lab, &item),
        ],
    );
}

#[test]
fn a_return_that_failed_is_done_when_the_run_goes_on_and_nobody_says_anything_again() {
    let lab = watched("", "");
    fs::write(
        lab.bin.join("does-3"),
        "echo 'fn label() {}' >> refund.rs\n",
    )
    .unwrap();
    let (item, key) = whose_return_failed(&lab, 133);
    assert_eq!(lab.calls("implement"), 2);

    resume(&lab, &key);
    let label = "fn refund() { skip_zero() }\nfn label() {}\n";
    assert_eq!(shows(&lab, &item, "refund.rs"), label);
    assert_eq!(steps_of(&lab, &key).0, [FilesWentBack::Brought]);
    assert!(prompt(&lab, 3).contains("Only the label."));
}

/// It is the push that refuses what was made for the base before.
#[test]
fn a_run_whose_base_was_changed_on_the_forge_goes_back_first_and_then_keeps_to_that_base() {
    let lab = watched("", "");
    release_begins(&lab);
    branch_gets(&lab, "release/2", "release.rs");
    fs::write(
        lab.bin.join("does-3"),
        "echo 'fn label() {}' >> refund.rs\n",
    )
    .unwrap();
    let (item, key) = whose_return_failed(&lab, 136);
    fs::write(lab.bin.join("retargeted"), "release/2").unwrap();
    let keep = format!("yw run retarget {key} --base 'release/2'");
    let says = status(&lab);
    assert!(says.contains("resume to go back"), "{says}");
    assert!(!says.contains(&keep), "{says}");

    resume(&lab, &key);
    assert_eq!(steps_of(&lab, &key).0, [FilesWentBack::Brought]);
    let says = status(&lab);
    assert!(says.contains(&keep), "{says}");
    // Its work ended before it was done with it, so an agent is at it once more.
    fs::write(lab.bin.join("does-4"), "echo more > more.rs\n").unwrap();
    let kept = lab.yw(&["run", "retarget", &key, "--base", "release/2"]);
    assert!(kept.status.success(), "{}", text(&kept.stderr));
    let label = "fn refund() { skip_zero() }\nfn label() {}\n";
    assert_eq!(shows(&lab, &item, "refund.rs"), label);
    assert_eq!(shows(&lab, &item, "release.rs"), "release.rs");
}

/// Neither can be had before the other: it takes no commit of others until it went back, and its return would
/// leave theirs out.
#[test]
fn a_run_that_is_to_go_back_below_a_commit_of_others_is_left_to_its_person() {
    let lab = watched("", "");
    let (item, key) = whose_return_failed(&lab, 135);
    by_hand(&lab, &item, "one.rs");
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(!resumed.status.success(), "{}", text(&resumed.stdout));
    for says in [text(&resumed.stderr), status(&lab)] {
        assert!(says.contains("o on there by hand"), "{says}");
        assert!(!says.contains("go-on-from"), "{says}");
    }
    assert_eq!(drift(&lab, &item, &key), ToldDrift::default());
}

#[test]
fn a_return_that_was_killed_between_two_files_waits_for_the_lock_it_left_and_then_brings_the_rest()
{
    let lab = watched("", "");
    let works = [
        "echo 'fn refund() { skip_zero() }' > refund.rs; echo one > note.rs\n",
        "echo 'fn refund() { skip_zero(); keep_button() }' > refund.rs; rm note.rs\n",
        "echo three > other.rs\n",
    ];
    for (call, does) in (1..).zip(works) {
        fs::write(lab.bin.join(format!("does-{call}")), does).unwrap();
    }
    let item = lab.item(134, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    told(&lab, &key, &["Drop the note."]);
    resume(&lab, &key);
    let second = published(&lab, &item);

    // Git writes the files one by one, and lets go of the index after the last of them.
    let falls = lab.bin.join("falls");
    fs::write(&falls, "").unwrap();
    let falls = format!(
        "case \"$3 $*\" in 'merge '*--no-overwrite-ignore*) if [ -f '{0}' ]; then rm '{0}'; \
         echo one > \"$2/note.rs\"; touch \"$(/usr/bin/git -C \"$2\" rev-parse \
         --path-format=absolute --git-path index.lock)\"; kill -9 $PPID; exit 1; fi ;; esac\n",
        falls.display()
    );
    before_git(&lab, &falls);
    told(&lab, &key, &["Keep the note.", "--back-to", "1", "--files"]);
    let killed = lab.yw(&["run", "resume", &key]);
    assert!(!killed.status.success(), "{}", text(&killed.stdout));
    let tree = tree(&lab, &key);
    let ask = ["rev-parse", "--path-format=absolute", "--git-path"];
    let lock = git(&tree, &[&ask[..], &["index.lock"]].concat());
    let lock = Path::new(lock.trim());
    let stands = || {
        let file = |name: &str| fs::read_to_string(tree.join(name)).unwrap();
        let head = git(&tree, &["rev-parse", "HEAD"]).trim().to_owned();
        (file("refund.rs"), file("note.rs"), lock.exists(), head)
    };
    let half = stands();
    assert!(half.0.contains("keep_button") && half.2, "{half:?}");

    let out = resume(&lab, &key);
    assert!(out.contains("index.lock"), "{out}");
    assert!(!out.contains("note.rs"), "it is on its way back: {out}");
    assert_eq!(stands(), half);
    assert_eq!(lab.calls("implement"), 2);
    assert_eq!(published(&lab, &item), second);

    fs::remove_file(lock).unwrap();
    resume(&lab, &key);
    for (file, holds) in [
        ("refund.rs", "fn refund() { skip_zero() }\n"),
        ("note.rs", "one\n"),
        ("other.rs", "three\n"),
    ] {
        assert_eq!(shows(&lab, &item, file), holds, "{file}");
    }
    assert_eq!(steps_of(&lab, &key).0, [FilesWentBack::Brought]);
}
