use yw_run::Expect;

use super::*;

#[test]
fn a_check_cannot_change_what_is_reviewed_or_pushed() {
    let mut factory = Factory::new(RIGHT, APPROVE, 2);
    factory.settings.checks[0]
        .command
        .push_str(" && echo 'unchecked edit' >> refund.rs");
    let progress = factory.work();
    assert!(
        matches!(progress.run.state(), State::Failed(_)),
        "{progress:?}"
    );
    assert_eq!(factory.reviewer.calls(), 0);
    assert!(read(&factory.tree().join("refund.rs")).contains("unchecked edit"));
    assert_eq!(
        git(&factory.tree(), &["status", "--porcelain"]),
        "M refund.rs"
    );
    assert_eq!(factory.body(), None);
}

#[test]
fn a_clean_commit_changed_after_approval_gets_its_own_checks_and_review() {
    let factory = Factory::new(RIGHT, APPROVE, 2);
    let mut intervened = false;
    let progress = factory.work_with(|progress| {
        if *progress.run.state() == State::Publishing && !intervened {
            intervened = true;
            factory.somebody_commits();
        }
    });
    assert_eq!(*progress.run.state(), published());
    assert_eq!(factory.reviewer.calls(), 2);
    assert!(factory.reviewer.prompt(2).contains("fn extra()"));
}

#[test]
fn reviewed_work_is_not_published_from_a_journal_that_lacks_its_approval() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    factory.stop_at = Some(State::Publishing);
    let mut kept = None;
    factory.work_with(|progress| {
        if *progress.run.state() == State::Publishing {
            kept = Some(serde_json::to_value(progress).unwrap());
        }
    });
    assert_eq!((factory.reviewer.calls(), factory.body()), (1, None));

    let mut kept = kept.unwrap();
    assert!(kept["run"]["review"].take().is_object());
    factory.stop_at = None;
    let progress = factory.go_on(serde_json::from_value(kept).unwrap(), |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(factory.reviewer.calls(), 2);
}

#[test]
fn a_new_remote_base_causes_a_second_review_before_the_first_push() {
    let factory = Factory::new(RIGHT, APPROVE, 2);
    let mut moved = None;
    let progress = factory.work_with(|progress| {
        if *progress.run.state() == State::Publishing && moved.is_none() {
            let remote = &factory.bench.remote;
            assert!(!git(remote, &["branch", "--list", "alice/42-refund"]).contains("refund"));
            fs::write(remote.join("extra.rs"), "fn extra() {}\n").unwrap();
            git(remote, &["add", "extra.rs"]);
            git(remote, &["commit", "-m", "Move the base"]);
            moved = Some(git(remote, &["rev-parse", "HEAD"]));
        }
    });
    assert_eq!(*progress.run.state(), published());
    assert_eq!(factory.reviewer.calls(), 2);
    assert_eq!(
        git(&factory.bench.remote, &["rev-parse", "alice/42-refund^"]),
        moved.unwrap()
    );
}

#[test]
fn a_stop_at_evidence_collection_takes_precedence_over_a_changed_tree() {
    use yw_run::{Check, Checks, Decision, Review};
    use yw_run_local::before_publication;

    let bench = Bench::new();
    let file = RunFile::parse(
        "[[run.checks]]\nname = 'check'\ncommand = 'true'\n\
         [[run.before_push]]\nname = 'proof'\ncommand = 'true'\n",
    );
    let settings = file.unwrap().settings;
    let place = bench
        .trees
        .make(&key("r-1"), &branch(), &settings.base)
        .unwrap();
    let checks = Checks::new(vec![Check {
        name: "check".to_owned(),
        expect: Expect::Pass,
        passed: true,
        output: String::new(),
        whole: None,
    }])
    .unwrap();
    let mut run = Run::new(key("r-1"), ItemId(42), settings.limits)
        .after(Step::Prepared(place.clone()), Spent::default())
        .unwrap()
        .after(Step::Implemented, Spent::default())
        .unwrap()
        .after(Step::Checked(checks), Spent::default())
        .unwrap();
    run.record_checked_head(place.base.clone());
    let run = run
        .after(
            Step::Reviewed(Review::new(Decision::Approve, Vec::new()).unwrap()),
            Spent::default(),
        )
        .unwrap();
    fs::write(place.tree.join("refund.rs"), "fn unfinished() {}\n").unwrap();

    let stop = Arc::new(AtomicBool::new(true));
    let checker = Checker::new(
        Environment::new(&|_| None, &[]),
        Duration::from_secs(1),
        Arc::clone(&stop),
    );
    let stopped = before_publication(
        &checker,
        &bench.trees,
        &settings,
        &bench.dir.path().join("records"),
        &run,
        &stop,
    )
    .unwrap_err();
    assert_eq!(stopped.0, Step::Stopped);
}
