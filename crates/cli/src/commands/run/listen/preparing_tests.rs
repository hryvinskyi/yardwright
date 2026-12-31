use super::*;

#[test]
fn one_preparation_runs_at_a_time_and_one_more_after_it_for_all_that_was_asked_meanwhile() {
    let mut rounds = Rounds::default();
    assert!(rounds.asked());
    assert_eq!([rounds.asked(), rounds.asked()], [false; 2]);
    assert!(rounds.ended());
    assert!(!rounds.asked(), "the second round runs");
    assert!(rounds.ended());
    assert!(!rounds.ended());
    assert_eq!(rounds, Rounds::None);
    assert!(rounds.asked());
}

#[test]
fn why_a_worktree_is_not_ready_is_what_was_said_of_it_last() {
    let printed = "warning: worktree1 could not be prepared: it ended with exit status 1.\n\
                   worktree2 is prepared.\n\
                   warning: worktree1 could not be prepared: it did not end in time.\n\
                   warning: worktree10 could not be prepared: nobody asked for this one.\n";
    let of = |name| why(printed, &WorktreeName::parse(name).unwrap());
    let said = "worktree1 could not be prepared: it did not end in time.";
    assert_eq!(of("worktree1").as_deref(), Some(said));
    assert_eq!(of("worktree2"), None);
}
