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
            fs::write(factory.tree().join("extra.rs"), "fn extra() {}\n").unwrap();
            git(&factory.tree(), &["add", "extra.rs"]);
            git(
                &factory.tree(),
                &[
                    "-c",
                    "core.hooksPath=/dev/null",
                    "commit",
                    "-m",
                    "Add another change",
                ],
            );
        }
    });
    assert_eq!(*progress.run.state(), published());
    assert_eq!(factory.reviewer.calls(), 2);
    assert!(factory.reviewer.prompt(2).contains("fn extra()"));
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
