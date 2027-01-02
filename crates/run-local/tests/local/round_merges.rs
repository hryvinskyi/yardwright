//! What the base got meanwhile, brought into the branch of a published run by its rounds.

use yw_run::{Assignment, Bringing, Unfinished};

use super::*;
use crate::copied_files::paths;

/// Puts `text` in `file` on the base, and answers the commit it stands at then.
pub(super) fn base_gets(factory: &Factory, file: &str, text: &str) -> CommitSha {
    let remote = &factory.bench.remote;
    fs::write(remote.join(file), text).unwrap();
    git(remote, &["add", "."]);
    git(remote, &["commit", "-q", "-m", "Meanwhile"]);
    git(&factory.bench.checkout, &["fetch", "-q", "origin"]);
    CommitSha::parse(&git(remote, &["rev-parse", "main"])).unwrap()
}

/// `progress` once its person asked for `base` in its branch, which stands where it was published.
pub(super) fn asked_for(factory: &mut Factory, base: &CommitSha, progress: Progress) -> Progress {
    factory.began_at = Some(CommitSha::parse(&on_the_forge(factory, "")).unwrap());
    taken_up(progress, Bringing::of_base(base.clone()))
}

/// `progress` taken up again in its tree, with what it `brings` into the branch.
fn taken_up(mut progress: Progress, brings: Bringing) -> Progress {
    let up = TakenUp {
        place: progress.run.workplace().unwrap().clone(),
        said: None,
        brings: Some(brings),
        goes_back: None,
        as_it_is: None,
    };
    progress.run = progress
        .run
        .after(Step::TakenUp(Box::new(up)), Spent::default())
        .unwrap();
    progress
}

fn on_the_forge(factory: &Factory, what: &str) -> String {
    let at = format!("alice/42-refund{what}");
    git(&factory.bench.remote, &["rev-parse", &at])
}

#[test]
fn a_tree_made_ready_again_gets_its_files_anew_also_when_their_copying_was_cut_off() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    let checkout = factory.bench.checkout.clone();
    fs::write(checkout.join(".git/info/exclude"), "config/local.toml\n").unwrap();
    fs::create_dir(checkout.join("config")).unwrap();
    let progress = factory.work();
    let base = base_gets(&factory, "other.rs", "fn other() {}\n");
    let unfinished = factory.tree().join("config/.yw-copying");
    fs::create_dir(unfinished.parent().unwrap()).unwrap();
    fs::write(&unfinished, "key =").unwrap();
    fs::write(checkout.join("config/local.toml"), "key = 2\n").unwrap();
    factory.settings.copy = paths(&["config/local.toml"]);
    factory.settings.prepare = vec![CheckCommand {
        name: "dependencies".to_owned(),
        command: "grep -q 2 config/local.toml".to_owned(),
        on: None,
    }];

    let asked = asked_for(&mut factory, &base, progress);
    let progress = factory.go_on(asked, |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(progress.run.unfinished(), None);
    assert!(!unfinished.exists());
}

#[test]
fn an_agent_does_not_work_on_what_is_said_once_git_would_take_a_copied_file() {
    let script = RIGHT.replacen("echo 'S", "echo 'key = 1' > local.toml; echo 'S", 1);
    let mut factory = Factory::new(&script, APPROVE, 0);
    let trees = factory.bench.trees.clone();
    factory.bench.trees = trees.with_copied(paths(&["local.toml"]));
    factory.desk.says_at(State::Checking, "Name the rule.");
    let ended = factory.work();
    let State::Failed(Failure::Broken(why)) = ended.run.state() else {
        panic!("{:?}", ended.run);
    };
    assert!(
        why.contains(
            "git does not ignore local.toml, and no commit takes what stands where run.copy puts"
        ),
        "{why}"
    );
    assert_eq!(factory.implementer.calls(), 1);
}

/// The work is whole in its commits then, and nobody has to look at the tree. What the check itself left
/// in the tree or committed is no work, so a person looks at that.
#[test]
fn a_check_after_which_git_would_take_a_copied_file_ends_the_work_as_the_work_itself_does_unless_it_changed_the_tree()
 {
    let script = RIGHT.replacen("echo 'S", "echo 'key = 1' > local.toml; echo 'S", 1);
    for (changes, wanted) in [
        ("", "git does not ignore local.toml"),
        (
            "; echo '// checked' >> refund.rs",
            "the assigned worktree has uncommitted changes",
        ),
        (
            "; echo '// checked' >> refund.rs; git -c core.hooksPath=/dev/null commit -qam Checked",
            "the assigned worktree changed commits during a stage",
        ),
    ] {
        let mut factory = Factory::new(&script, APPROVE, 0);
        let trees = factory.bench.trees.clone();
        factory.bench.trees = trees.with_copied(paths(&["local.toml"]));
        let ignored = factory.bench.checkout.join(".git/info/exclude");
        fs::write(&ignored, "local.toml\n").unwrap();
        let tests = CheckCommand {
            name: "tests".to_owned(),
            command: format!(": > '{}'{changes}", ignored.display()),
            on: None,
        };
        factory.settings.checks = vec![tests.into()];
        let ended = factory.work();
        let why = match ended.run.state() {
            State::Failed(Failure::Broken(why)) if changes.is_empty() => why,
            State::Failed(Failure::WorkChanged(why)) if !changes.is_empty() => why,
            state => panic!("'{changes}': {state:?}"),
        };
        assert!(why.contains(wanted), "{why}");
    }
}

/// A base that stops ignoring a copied file while the run waits, brought in by itself or with a conflict
/// that the agent settles.
#[test]
fn a_merge_that_has_git_ignore_a_copied_file_no_more_leaves_it_out_and_ends_the_work() {
    for has_conflict in [false, true] {
        let mut factory = Factory::new(&SETTLES_AT_LAST.replacen("2)", "never)", 1), APPROVE, 0);
        factory.settings.copy = paths(&["config/local.toml"]);
        let trees = factory.bench.trees.clone();
        factory.bench.trees = trees.with_copied(factory.settings.copy.clone());
        base_gets(&factory, ".gitignore", "config/\n");
        let progress = factory.work();
        assert_eq!(*progress.run.state(), published());
        for dir in [&factory.bench.checkout, &factory.tree()] {
            fs::create_dir_all(dir.join("config")).unwrap();
            fs::write(dir.join("config/local.toml"), "key = 1\n").unwrap();
        }
        let ignored = factory.bench.checkout.join(".git/info/exclude");
        fs::write(&ignored, "").unwrap();
        git(&factory.bench.checkout, &["merge", "-q", "origin/main"]);
        if has_conflict {
            base_gets(&factory, "refund.rs", "fn refund() { log() }\n");
        }
        let base = base_gets(&factory, ".gitignore", "target/\n");

        let asked = asked_for(&mut factory, &base, progress);
        let progress = factory.go_on(asked, |_| {});
        let Some(Unfinished::Failed(Failure::Broken(why))) = progress.run.unfinished() else {
            panic!("{has_conflict}: {:?}", progress.run);
        };
        assert!(why.contains("config/local.toml"), "{why}");
        assert!(why.contains("alice/42-refund"), "{why}");
        let held = git(
            &factory.tree(),
            &["log", "--format=", "--name-only", "HEAD"],
        );
        assert!(
            held.contains("refund.rs") && !held.contains("config/"),
            "{held}"
        );
        let merged = ["merge-base", "--is-ancestor", base.as_str(), "HEAD"];
        git(&factory.tree(), &merged);
    }
}

/// An agent that leaves the conflict as it is when it is first asked to settle it.
const SETTLES_AT_LAST: &str = "1) echo 'fn refund() { skip_zero() }' > refund.rs; echo 'Skipped refunds of zero.' ;;\n\
     2) echo 'Looked at it.' ;;\n\
     *) echo 'fn refund() { skip_zero(); log() }' > refund.rs; echo 'Kept both.' ;;";

#[test]
fn a_base_that_goes_with_the_work_is_merged_checked_and_reviewed_without_the_agent() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    let progress = factory.work();
    let before = on_the_forge(&factory, "");
    let base = base_gets(&factory, "other.rs", "fn other() {}\n");
    factory.settings.prepare = vec![CheckCommand {
        name: "dependencies".to_owned(),
        command: "test -e other.rs".to_owned(),
        on: None,
    }];

    let asked = asked_for(&mut factory, &base, progress);
    let progress = factory.go_on(asked, |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(progress.run.unfinished(), None);
    assert_eq!(
        (factory.implementer.calls(), factory.reviewer.calls()),
        (1, 2)
    );
    assert_eq!(on_the_forge(&factory, "^1"), before);
    assert_eq!(on_the_forge(&factory, "^2"), base.as_str());
    assert!(!factory.reviewer.prompt(2).contains("fn other()"));
}

#[test]
fn conflicts_with_the_base_are_settled_by_the_agent_and_no_mark_of_them_is_published() {
    let mut factory = Factory::new(SETTLES_AT_LAST, APPROVE, 1);
    let progress = factory.work();
    let base = base_gets(&factory, "refund.rs", "fn refund() { log() }\n");

    let asked = asked_for(&mut factory, &base, progress);
    let progress = factory.go_on(asked, |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!((factory.implementer.calls(), progress.run.fixes()), (3, 1));
    assert!(factory.implementer.prompt(2).contains("- `refund.rs`"));
    assert_eq!(on_the_forge(&factory, "^2"), base.as_str());
    assert_eq!(
        git(
            &factory.bench.remote,
            &["show", "alice/42-refund:refund.rs"]
        ),
        "fn refund() { skip_zero(); log() }"
    );
}

#[test]
fn the_answer_of_an_agent_that_settled_a_conflict_tells_the_change_from_then_on() {
    let script = format!(
        "1) echo 'fn refund() {{ skip_zero() }}' > refund.rs; echo 'Skipped refunds of zero.' ;;\n\
         *) echo 'fn refund() {{ skip_zero(); log() }}' > refund.rs; {TELLS_WHY} ;;"
    );
    let mut factory = Factory::new(&script, APPROVE, 0);
    let progress = factory.work();
    let base = base_gets(&factory, "refund.rs", "fn refund() { log() }\n");

    let asked = asked_for(&mut factory, &base, progress);
    let progress = factory.go_on(asked, |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(progress.summary, "Skipped them.");
    assert_eq!(progress.why, "They cost a fee.");
    assert_eq!(progress.changes, ["Refunds of zero are free."]);
}

/// Has an agent change the last line of `notes.md`, which begins with the line `first` and has these
/// git `attributes`, and settle its conflict with the base by leaving the marks at first. Answers how
/// often the agent worked and what is published then.
fn settled(attributes: &str, first: &str) -> (u32, String) {
    let script = format!(
        "1) {{RIGHT_FIX}}; printf '%s\\n' '{first}' 'free of charge' > notes.md; echo 'Said so.' ;;\n\
         2) echo 'Looked at it.' ;;\n\
         *) printf '%s\\n' '{first}' 'free of charge, and logged' > notes.md; echo 'Kept both.' ;;"
    )
    .replace("{RIGHT_FIX}", "echo 'fn refund() { skip_zero() }' > refund.rs");
    let mut factory = Factory::new(&script, APPROVE, 1);
    base_gets(&factory, ".gitattributes", attributes);
    base_gets(&factory, "notes.md", &format!("{first}\ncharged\n"));
    let progress = factory.work();
    let base = base_gets(
        &factory,
        "notes.md",
        &format!("{first}\ncharged and logged\n"),
    );

    let asked = asked_for(&mut factory, &base, progress);
    let progress = factory.go_on(asked, |_| {});
    assert_eq!(progress.run.unfinished(), None, "{attributes:?} {first:?}");
    let notes = ["show", "alice/42-refund:notes.md"];
    (
        factory.implementer.calls(),
        git(&factory.bench.remote, &notes),
    )
}

#[test]
fn a_mark_is_known_by_its_words_whatever_its_length_and_a_files_own_marks_stay() {
    let longer = "notes.md conflict-marker-size=20\n";
    for (attributes, first) in [(longer, "Refunds"), ("\n", "<<<<<<< HEAD")] {
        let (calls, notes) = settled(attributes, first);
        assert_eq!(notes, format!("{first}\nfree of charge, and logged"));
        assert_eq!(calls, 3, "{attributes:?} {first:?}");
    }
}

#[test]
fn a_file_that_one_side_removed_goes_back_to_an_agent_that_neither_touched_nor_named_it() {
    for (decides, stays) in [
        ("rm legacy.rs; echo 'Took it out.'", false),
        ("echo 'The callers still need legacy.rs.'", true),
    ] {
        let script = format!(
            "1) echo 'fn refund() {{ skip_zero() }}' > refund.rs; echo 'fn old() {{ skip_zero() }}' > legacy.rs; echo 'Both.' ;;\n\
             2) echo 'Looked at it.' ;;\n\
             *) {decides} ;;"
        );
        let mut factory = Factory::new(&script, APPROVE, 1);
        base_gets(&factory, "legacy.rs", "fn old() {}\n");
        let progress = factory.work();
        git(&factory.bench.remote, &["rm", "-q", "legacy.rs"]);
        let base = base_gets(&factory, "other.rs", "fn other() {}\n");

        let asked = asked_for(&mut factory, &base, progress);
        let progress = factory.go_on(asked, |_| {});
        assert_eq!(*progress.run.state(), published(), "{decides}");
        assert_eq!(factory.implementer.calls(), 3, "{decides}");
        let files = git(
            &factory.bench.remote,
            &["ls-tree", "--name-only", "alice/42-refund"],
        );
        assert_eq!(files.contains("legacy.rs"), stays, "{decides}: {files}");
    }
}

#[test]
fn a_conflict_settled_once_is_not_met_again_when_the_base_moves_on() {
    let mut factory = Factory::new(&SETTLES_AT_LAST.replacen("2)", "never)", 1), APPROVE, 0);
    let progress = factory.work();
    let base = base_gets(&factory, "refund.rs", "fn refund() { log() }\n");
    let mut newer = None;
    let asked = asked_for(&mut factory, &base, progress);
    let progress = factory.go_on(asked, |progress| {
        if *progress.run.state() == State::Publishing && newer.is_none() {
            newer = Some(base_gets(&factory, "other.rs", "fn other() {}\n"));
        }
    });
    assert_eq!(*progress.run.state(), published());
    assert_eq!(progress.run.unfinished(), None);
    assert_eq!(factory.implementer.calls(), 2);
    assert_eq!(on_the_forge(&factory, "^2"), newer.unwrap().as_str());
}

#[test]
fn a_run_stopped_while_a_conflict_is_settled_keeps_its_work_and_no_half_of_the_merge() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    let progress = factory.work();
    let before = on_the_forge(&factory, "");
    let base = base_gets(&factory, "refund.rs", "fn refund() { log() }\n");
    factory.stop_at = Some(State::Implementing(Assignment::Conflicts));

    let asked = asked_for(&mut factory, &base, progress);
    let progress = factory.go_on(asked, |_| {});
    assert_eq!(progress.run.unfinished(), Some(&Unfinished::Stopped));
    let tree = factory.tree();
    assert!(read(&tree.join("refund.rs")).contains("<<<<<<<"));
    let place = progress.run.workplace().unwrap();
    let kept = factory.bench.trees.rescue(place, "Left").unwrap();
    assert_eq!(kept.as_str(), before);
    assert_eq!(
        read(&tree.join("refund.rs")),
        "fn refund() { skip_zero() }\n"
    );
}

#[test]
fn what_the_agent_made_of_a_conflict_is_reviewed_though_what_is_said_next_changes_nothing() {
    let mut factory = Factory::new(&SETTLES_AT_LAST.replacen("2)", "never)", 1), APPROVE, 0);
    let progress = factory.work();
    let place = progress.run.workplace().unwrap().clone();
    fs::write(place.tree.join("refund.rs"), "fn refund() { zero() }\n").unwrap();
    let left = factory.bench.trees.commit(&place.tree, "Left").unwrap();
    git(
        &factory.bench.remote,
        &["checkout", "-q", "alice/42-refund"],
    );
    base_gets(&factory, "refund.rs", "fn refund() { log() }\n");
    let shown = CommitSha::parse(&on_the_forge(&factory, "")).unwrap();
    factory.began_at = Some(left);
    factory.shown = Some(shown.clone());
    factory.stop_at = Some(State::Publishing);

    let up = taken_up(
        progress,
        Bringing {
            base: place.base,
            ..Bringing::of_base(shown)
        },
    );
    factory.desk.says_at(State::Checking, "Is that all?");
    factory.go_on(up, |_| {});
    assert_eq!(factory.implementer.calls(), 3);
    assert_eq!(factory.reviewer.calls(), 2);
}
