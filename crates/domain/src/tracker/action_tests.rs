//! A tracker action's states: the names they are stored by, which of them are finished, and the
//! moves each state allows.

use std::slice;

use crate::ids::{ActionId, ItemId};
use crate::member::{ExternalLogin, Role};
use crate::testing::{ALICE, BOB, at};
use crate::tracker::{Action, ActionOn, ActionPayload, ActionState, ActionTransitionError};

fn action(state: ActionState) -> Action {
    Action {
        id: ActionId(1),
        on: ActionOn::Item(ItemId(7)),
        key: None,
        author: Some(ALICE),
        payload: ActionPayload::SetFields,
        logins: Vec::new(),
        state,
        attempts: 2,
        not_before: None,
        last_error: None,
        result: None,
        version: 3,
        created_at: at(0),
        updated_at: at(0),
    }
}

#[test]
fn every_state_is_stored_by_one_name_and_read_back_from_it() {
    let names = [
        (ActionState::Queued, "queued"),
        (ActionState::Held, "held"),
        (ActionState::Running, "running"),
        (ActionState::Done, "done"),
        (ActionState::Failed, "failed"),
        (ActionState::Blocked, "blocked"),
        (ActionState::Cancelled, "cancelled"),
        (ActionState::WaitingForToken, "waiting_for_token"),
        (ActionState::Unknown, "unknown"),
    ];
    assert_eq!(names.len(), ActionState::ALL.len());
    for (state, name) in names {
        assert_eq!(state.key(), name);
        assert_eq!(ActionState::parse(name), Some(state));
    }
    assert_eq!(ActionState::parse("skipped"), None);
}

#[test]
fn done_failed_blocked_and_cancelled_are_finished_and_the_rest_are_not() {
    let rows = [
        (ActionState::Queued, false),
        (ActionState::Held, false),
        (ActionState::Running, false),
        (ActionState::Done, true),
        (ActionState::Failed, true),
        (ActionState::Blocked, true),
        (ActionState::Cancelled, true),
        (ActionState::WaitingForToken, false),
        (ActionState::Unknown, false),
    ];
    for (state, finished) in rows {
        assert_eq!(state.is_finished(), finished, "{state:?}");
    }
}

#[test]
fn every_unfinished_action_can_be_blocked_and_no_finished_one() {
    for state in ActionState::ALL {
        let mut blocked = action(state);
        let outcome = blocked.block(at(5), "the issue is gone");
        if state.is_finished() {
            assert_eq!(
                outcome,
                Err(ActionTransitionError {
                    from: state,
                    to: ActionState::Blocked
                }),
                "{state:?}"
            );
            assert_eq!(blocked, action(state), "{state:?} is left as it was");
        } else {
            assert_eq!(outcome, Ok(()), "{state:?}");
            assert_eq!(blocked.state, ActionState::Blocked);
            assert_eq!(blocked.trouble(), Some("the issue is gone"));
            assert_eq!(blocked.attempts, 2, "blocking spends no attempt");
            assert_eq!(blocked.version, 4);
            assert_eq!(blocked.updated_at, at(5));
        }
    }
}

#[test]
fn a_held_intent_ends_done_with_its_result_or_unknown_when_nobody_saw_its_outcome() {
    let mut done = action(ActionState::Held);
    done.succeed(at(1), "gh:acme/widgets#42").unwrap();
    assert_eq!(done.state, ActionState::Done);
    assert_eq!(done.result.as_deref(), Some("gh:acme/widgets#42"));
    assert_eq!(done.version, 4);

    let mut lost = action(ActionState::Held);
    lost.lose(at(1)).unwrap();
    assert_eq!(lost.state, ActionState::Unknown);

    for (mut queued, to) in [
        (action(ActionState::Queued), ActionState::Done),
        (action(ActionState::Queued), ActionState::Unknown),
    ] {
        let outcome = if to == ActionState::Done {
            queued.succeed(at(1), "x")
        } else {
            queued.lose(at(1))
        };
        assert_eq!(
            outcome,
            Err(ActionTransitionError {
                from: ActionState::Queued,
                to
            })
        );
    }
}

#[test]
fn only_an_action_waiting_for_its_token_goes_back_in_the_queue() {
    let mut waiting = action(ActionState::WaitingForToken);
    waiting.requeue(at(2)).unwrap();
    assert_eq!(waiting.state, ActionState::Queued);
    assert_eq!(waiting.attempts, 2);
    assert_eq!(
        action(ActionState::Blocked).requeue(at(2)),
        Err(ActionTransitionError {
            from: ActionState::Blocked,
            to: ActionState::Queued
        })
    );
}

#[test]
fn an_action_that_has_not_started_can_be_cancelled_and_a_running_one_cannot() {
    for state in [ActionState::Queued, ActionState::WaitingForToken] {
        let mut cancelled = action(state);
        cancelled.cancel(at(3), "superseded").unwrap();
        assert_eq!(cancelled.state, ActionState::Cancelled, "{state:?}");
        assert_eq!(cancelled.result.as_deref(), Some("superseded"));
    }
    assert_eq!(
        action(ActionState::Running).cancel(at(3), "superseded"),
        Err(ActionTransitionError {
            from: ActionState::Running,
            to: ActionState::Cancelled
        })
    );
}

#[test]
fn a_write_whose_token_the_tracker_refused_waits_for_its_authors_token_spending_no_attempt() {
    for (state, from) in [
        (ActionState::Held, ActionState::Held),
        (ActionState::Running, ActionState::Queued),
    ] {
        let mut waiting = action(state);
        waiting.wait_for_token(at(4), from).unwrap();
        assert_eq!(waiting.state, ActionState::WaitingForToken, "{state:?}");
        assert_eq!(waiting.attempts, 2, "{state:?}");
        assert_eq!(waiting.version, 4);
    }
    assert_eq!(
        action(ActionState::Queued).wait_for_token(at(4), ActionState::Queued),
        Err(ActionTransitionError {
            from: ActionState::Queued,
            to: ActionState::WaitingForToken
        })
    );
}

#[test]
fn a_queued_or_unknown_action_starts_running_and_says_where_it_started_from() {
    for state in ActionState::ALL {
        let mut started = action(state);
        let outcome = started.start(at(1));
        if matches!(state, ActionState::Queued | ActionState::Unknown) {
            assert_eq!(outcome, Ok(state), "{state:?}");
            assert_eq!(started.state, ActionState::Running);
            assert_eq!(started.attempts, 2, "starting spends no attempt");
            assert_eq!(started.version, 4);
        } else {
            assert_eq!(
                outcome,
                Err(ActionTransitionError {
                    from: state,
                    to: ActionState::Running
                }),
                "{state:?}"
            );
            assert_eq!(started, action(state), "{state:?} is left as it was");
        }
    }
}

#[test]
fn a_running_write_that_landed_ends_done_and_one_whose_answer_never_came_is_unknown() {
    let mut done = action(ActionState::Running);
    done.succeed(at(1), "done").unwrap();
    assert_eq!(done.state, ActionState::Done);
    assert_eq!(done.result.as_deref(), Some("done"));

    let mut lost = action(ActionState::Running);
    lost.lose(at(1)).unwrap();
    assert_eq!(lost.state, ActionState::Unknown);
}

#[test]
fn a_missed_write_spends_an_attempt_and_waits_longer_each_time_until_its_attempts_run_out() {
    struct Row {
        from: ActionState,
        attempts: u32,
        may_have_landed: bool,
        state: ActionState,
        not_before: Option<time::OffsetDateTime>,
    }
    let rows = [
        // the first miss of a write that surely did not land waits 30 s in the queue
        Row {
            from: ActionState::Queued,
            attempts: 0,
            may_have_landed: false,
            state: ActionState::Queued,
            not_before: Some(at(10) + time::Duration::seconds(30)),
        },
        // a write with no answer may have landed: it is found out before it is written again
        Row {
            from: ActionState::Queued,
            attempts: 0,
            may_have_landed: true,
            state: ActionState::Unknown,
            not_before: Some(at(10) + time::Duration::seconds(30)),
        },
        // a write nobody knew the outcome of stays unknown after a miss
        Row {
            from: ActionState::Unknown,
            attempts: 0,
            may_have_landed: false,
            state: ActionState::Unknown,
            not_before: Some(at(10) + time::Duration::seconds(30)),
        },
        // the fifth miss gives up
        Row {
            from: ActionState::Queued,
            attempts: 4,
            may_have_landed: false,
            state: ActionState::Failed,
            not_before: None,
        },
    ];
    for row in rows {
        let mut missed = Action {
            attempts: row.attempts,
            ..action(ActionState::Running)
        };
        missed
            .miss(at(10), "GitHub answered 502", row.from, row.may_have_landed)
            .unwrap();
        assert_eq!(missed.state, row.state, "{:?}", row.from);
        assert_eq!(missed.attempts, row.attempts + 1);
        assert_eq!(missed.not_before, row.not_before, "{:?}", row.from);
        assert_eq!(missed.last_error.as_deref(), Some("GitHub answered 502"));
    }
    assert_eq!(
        action(ActionState::Queued).miss(at(10), "x", ActionState::Queued, false),
        Err(ActionTransitionError {
            from: ActionState::Queued,
            to: ActionState::Queued
        })
    );
}

#[test]
fn a_write_put_off_by_a_limit_spends_no_attempt_and_returns_to_where_it_started() {
    for from in [ActionState::Queued, ActionState::Unknown] {
        let mut deferred = action(ActionState::Running);
        deferred.defer(at(1), at(3), from).unwrap();
        assert_eq!(deferred.state, from);
        assert_eq!(deferred.attempts, 2);
        assert_eq!(deferred.not_before, Some(at(3)));
    }
}

#[test]
fn a_running_write_with_nothing_left_to_write_is_withdrawn_with_its_reason() {
    let mut withdrawn = action(ActionState::Running);
    withdrawn.withdraw(at(1), "the claim was refused").unwrap();
    assert_eq!(withdrawn.state, ActionState::Cancelled);
    assert_eq!(withdrawn.result.as_deref(), Some("the claim was refused"));
    assert!(action(ActionState::Queued).withdraw(at(1), "x").is_err());
}

#[test]
fn an_actions_author_settles_it_and_an_admin_settles_anyones() {
    let alices = action(ActionState::Blocked);
    let nobodys = Action {
        author: None,
        ..action(ActionState::Blocked)
    };
    let rows = [
        (&alices, ALICE, Role::Member, true),
        (&alices, BOB, Role::Member, false),
        (&alices, BOB, Role::Admin, true),
        (&nobodys, BOB, Role::Member, false),
    ];
    for (action, member, role, settles) in rows {
        assert_eq!(
            action.is_settled_by(member, role),
            settles,
            "{:?} filed it, {member:?} asks as {role:?}",
            action.author
        );
    }
}

#[test]
fn a_blocked_or_failed_action_is_retried_afresh_and_a_removed_members_under_the_admins_token() {
    let mut removed = Action {
        not_before: Some(at(2)),
        ..action(ActionState::Unknown)
    };
    let alices = ExternalLogin::parse("alice-gh").unwrap();
    removed.lose_author(at(3), Some(&alices)).unwrap();
    assert_eq!(removed.trouble(), Some("member_removed"));
    assert_eq!(removed.retry(at(5), BOB), Ok(true));
    assert_eq!(removed.trouble(), None);
    assert_eq!(
        removed.logins,
        slice::from_ref(&alices),
        "it can be there under that login"
    );
    assert_eq!(removed.state, ActionState::Queued);
    assert_eq!(removed.author, Some(BOB));
    assert_eq!(removed.attempts, 0);
    assert_eq!(removed.not_before, None);
    assert!(
        removed.may_have_landed(removed.state),
        "nobody says whether it was sent"
    );
    let bobs = ExternalLogin::parse("bob-gh").unwrap();
    removed.lose_author(at(6), Some(&bobs)).unwrap();
    assert_eq!(removed.logins, [alices, bobs], "both can have written it");

    let mut failed = Action {
        last_error: Some("GitHub answered 502".to_owned()),
        ..action(ActionState::Failed)
    };
    assert_eq!(failed.retry(at(5), BOB), Ok(false));
    assert_eq!(failed.state, ActionState::Queued);
    assert_eq!(failed.author, Some(ALICE), "its author's token writes it");
    assert_eq!(failed.attempts, 0);
    assert!(
        failed.may_have_landed(failed.state),
        "its last answer may have been lost"
    );
    let from = failed.start(at(6)).unwrap();
    failed
        .miss(at(7), "GitHub answered 502", from, false)
        .unwrap();
    assert!(failed.is_in_doubt(), "a look that failed settles nothing");

    for state in [
        ActionState::Queued,
        ActionState::Done,
        ActionState::Cancelled,
    ] {
        assert!(action(state).retry(at(5), BOB).is_err(), "{state:?}");
    }
}

#[test]
fn an_admin_cancels_a_blocked_or_failed_action() {
    for state in [ActionState::Blocked, ActionState::Failed] {
        let mut cancelled = action(state);
        cancelled.cancel(at(3), "cancelled by an admin").unwrap();
        assert_eq!(cancelled.state, ActionState::Cancelled, "{state:?}");
    }
    assert!(action(ActionState::Done).cancel(at(3), "x").is_err());
    assert!(action(ActionState::Unknown).cancel(at(3), "x").is_err());
}

#[test]
fn a_write_may_have_landed_when_it_was_unknown_tried_before_or_sent_while_someone_waited() {
    let fresh = Action {
        attempts: 0,
        ..action(ActionState::Queued)
    };
    let rows = [
        // queued and never sent: nothing to look for
        (fresh.clone(), ActionState::Queued, false),
        // nobody knows whether it landed
        (fresh.clone(), ActionState::Unknown, true),
        // an earlier attempt may have landed before its answer was lost
        (action(ActionState::Queued), ActionState::Queued, true),
        // a member's request sent it once, under this login
        (
            Action {
                logins: vec![ExternalLogin::parse("alice-gh").unwrap()],
                ..fresh
            },
            ActionState::Queued,
            true,
        ),
    ];
    for (action, from, landed) in rows {
        assert_eq!(
            action.may_have_landed(from),
            landed,
            "{action:?} from {from:?}"
        );
    }
}

#[test]
fn only_a_write_that_may_run_and_whose_last_answer_is_unknown_is_in_doubt() {
    let mut retried = action(ActionState::Failed);
    retried.retry(at(1), ALICE).unwrap();
    let mut waiting = action(ActionState::Unknown);
    let from = waiting.start(at(2)).unwrap();
    waiting.wait_for_token(at(3), from).unwrap();
    for (action, in_doubt) in [
        (action(ActionState::Unknown), true),
        (retried, true),
        (action(ActionState::Queued), false),
        (waiting, false),
    ] {
        assert_eq!(action.is_in_doubt(), in_doubt, "{action:?}");
    }
}

#[test]
fn an_opening_whose_asking_request_was_refused_is_unknown_and_says_so() {
    let mut lost = action(ActionState::Held);
    lost.lose_unasked(at(1)).unwrap();
    assert_eq!(lost.state, ActionState::Unknown);
    assert!(lost.was_unasked());
    let mut plain = action(ActionState::Held);
    plain.lose(at(1)).unwrap();
    assert!(!plain.was_unasked());
    let mut queued = action(ActionState::Queued);
    assert!(queued.lose_unasked(at(1)).is_err());
}

#[test]
fn a_write_that_waited_for_a_token_goes_back_to_being_looked_for_when_it_may_have_landed() {
    let fresh = Action {
        attempts: 0,
        ..action(ActionState::Queued)
    };
    let mut unasked = Action {
        attempts: 0,
        ..action(ActionState::Held)
    };
    unasked.lose_unasked(at(1)).unwrap();
    let mut retried = action(ActionState::Failed);
    retried.retry(at(1), ALICE).unwrap();
    let rows = [
        // nobody knew whether it landed before it waited
        (
            Action {
                state: ActionState::Unknown,
                ..fresh.clone()
            },
            ActionState::Unknown,
            true,
        ),
        // never sent before it waited: nothing to look for
        (fresh, ActionState::Queued, false),
        // lost for a refused request: still withdrawn when it never landed
        (unasked, ActionState::Unknown, true),
        // tried again by its author after its attempts ran out
        (retried, ActionState::Unknown, true),
    ];
    for (before, state, unknown) in rows {
        let unasked = before.was_unasked();
        let mut waited = before.clone();
        let from = waited.start(at(2)).unwrap();
        waited.wait_for_token(at(3), from).unwrap();
        waited.requeue(at(4)).unwrap();
        assert_eq!(waited.state, state, "{before:?}");
        assert_eq!(waited.may_have_landed(waited.state), unknown, "{before:?}");
        assert_eq!(waited.was_unasked(), unasked, "{before:?}");
        assert_eq!(waited.attempts, 0, "waiting spends no attempt");
    }
}
