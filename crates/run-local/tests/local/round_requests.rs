//! A review of a run's open pull request that its person asks for, by its rounds.

use yw_domain::run::wishes::WordsWish;
use yw_run::{Decision, LookOver, LookedOver, ReviewRequest};

use super::*;

/// `progress` of a run whose pull request waits, once its person asked a reviewer to look at it.
fn asked(mut progress: Progress, text: &str) -> Progress {
    let request = SaidToRun {
        key: SendingKey::parse("w-9").unwrap(),
        wish: Some(WordsWish::for_review(None)),
        ..words(text)
    };
    let look = LookOver {
        place: progress.run.workplace().unwrap().clone(),
        request: ReviewRequest::try_from(request).unwrap(),
    };
    let look = Step::LookOver(Box::new(look));
    progress.run = progress.run.after(look, Spent::default()).unwrap();
    progress
}

#[test]
fn a_review_on_request_judges_the_branch_as_it_stands_and_leads_to_no_work() {
    let reviewer = format!("2) {REVISE}\n{APPROVE}");
    let mut factory = Factory::new(RIGHT, &reviewer, 1);
    let progress = factory.work();
    let shown = git(&factory.tree(), &["rev-parse", "HEAD"]);
    factory.shown = Some(CommitSha::parse(&shown).unwrap());
    factory.somebody_commits();
    let head = git(&factory.tree(), &["rev-parse", "HEAD"]);
    let review = progress.run.review().cloned();

    factory
        .desk
        .says_at(State::LookingOver, "Keep the old button.");
    let looked = factory.go_on(asked(progress, "Look at the rounding."), |_| {});
    assert_eq!(*looked.run.state(), published());
    let Some(LookedOver::Judged(found)) = looked.run.looked_over() else {
        panic!("{:?}", looked.run)
    };
    assert_eq!(
        (found.decision(), found.findings().len()),
        (Decision::Revise, 1)
    );
    assert_eq!((looked.reviews, looked.run.review()), (2, review.as_ref()));
    assert_eq!(factory.implementer.calls(), 1);
    assert_eq!(git(&factory.tree(), &["rev-parse", "HEAD"]), head);
    assert!(factory.desk.waits.borrow().is_some(), "what they say waits");

    let prompt = factory.reviewer.prompt(2);
    for part in ["Look at the rounding.", "+fn extra() {}", &shown] {
        assert!(prompt.contains(part), "{part} in {prompt}");
    }
}

#[test]
fn a_reviewer_that_was_asked_for_and_changed_the_work_leaves_the_branch_as_it_was_and_no_finding() {
    let approves = r#"echo '{"verdict":"approve","findings":[]}'"#;
    let writes = "echo 'fn mine() {}' > refund.rs; echo 'fn mine() {}' > mine.rs";
    let commits = "git add -A; git -c core.hooksPath=/dev/null commit -q -m Mine";
    for changes in [writes.to_owned(), format!("{writes}; {commits}")] {
        let factory = Factory::new(RIGHT, &format!("2) {changes}; {approves} ;;\n{APPROVE}"), 1);
        let progress = factory.work();
        let head = git(&factory.tree(), &["rev-parse", "HEAD"]);
        let looked = factory.go_on(asked(progress, "Look at the rounding."), |_| {});
        assert_eq!(factory.reviewer.calls(), 2);
        assert_eq!(*looked.run.state(), published());
        assert_eq!(
            looked.run.looked_over(),
            Some(&LookedOver::Failed(Failure::ReviewerChangedTheWork)),
            "{changes}"
        );
        assert_eq!(looked.reviews, 1, "{changes}");
        assert_eq!(git(&factory.tree(), &["rev-parse", "HEAD"]), head);
        assert_eq!(git(&factory.tree(), &["status", "--porcelain"]), "");
    }
}

#[test]
fn a_review_whose_process_ended_begins_again_on_the_work_as_the_first_reviewer_found_it() {
    let factory = Factory::new(RIGHT, APPROVE, 1);
    let progress = factory.work();
    let head = git(&factory.tree(), &["rev-parse", "HEAD"]);
    let mut launched = None;
    factory.go_on(asked(progress, "Look at the rounding."), |progress| {
        if *progress.run.state() == State::LookingOver {
            launched = Some(progress.clone());
        }
    });
    // Its reviewer had written a file and committed another by the time the process ended.
    factory.somebody_commits();
    fs::write(factory.tree().join("refund.rs"), "fn mine() {}\n").unwrap();

    let looked = factory.go_on(launched.unwrap(), |_| {});
    let ended = looked.run.looked_over();
    assert!(matches!(ended, Some(LookedOver::Judged(_))), "{ended:?}");
    assert!(!factory.reviewer.prompt(3).contains("fn extra() {}"));
    assert_eq!(git(&factory.tree(), &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&factory.tree(), &["status", "--porcelain"]), "");
}
