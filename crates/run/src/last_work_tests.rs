//! Which checks judge the last work of a run, whatever comes before and after them.

use super::*;

/// Two steps of work, each judged by the required checks.
fn work_twice() -> Pipeline {
    pipeline(vec![
        ("skip", work("Skip the refund.")),
        ("skipped", required()),
        ("keep", work("Keep the button.")),
        ("kept", required()),
    ])
}

#[test]
fn only_the_first_checks_after_the_last_work_judge_it_and_each_time_they_run_again() {
    let judges = |pipeline: &Pipeline, steps: Vec<Step>| {
        let run = new_run(limits(Duration::HOUR, 0, None)).following(pipeline.clone());
        walk(run, steps).judges_last_work()
    };
    let with = |steps: Vec<Step>, more: Step| [steps, vec![more]].concat();
    let usual = Pipeline::feature();
    assert!(!judges(usual, vec![prepared()]));
    assert!(judges(usual, vec![prepared(), Step::Implemented]));
    assert!(!judges(usual, to_review()));
    assert!(judges(usual, with(to_review(), Step::Recheck)));
    assert!(!judges(usual, to_ci()));

    let own = &a_test_first();
    assert!(!judges(own, to_red()));
    assert!(judges(own, to_the_last_checks()));
    assert!(!judges(own, with(to_the_last_checks(), passed())));
    assert!(judges(own, with(to_the_review(), Step::Recheck)));

    let twice = &work_twice();
    assert!(!judges(twice, to_red()));
    assert!(judges(twice, to_the_last_checks()));
}
