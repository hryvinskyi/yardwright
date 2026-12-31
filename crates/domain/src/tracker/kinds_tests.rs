//! The kinds of tracker action: what holds each back on its item, what becomes of one that
//! arrives while others wait, and what each needs to run.

use crate::ids::{ActionId, ItemId, MemberId};
use crate::item::Title;
use crate::testing::{ALICE, BOB, at};
use crate::tracker::{
    Action, ActionKind, ActionOn, ActionPayload, ActionState, ActionTarget, Arrival, Close,
    CloseReason, Comment, CommentBody, CommentMarker, CreateIssue, IssueBody, IssueNumber, Needs,
    TrackerRepo, blockers,
};

fn create() -> ActionPayload {
    ActionPayload::CreateIssue(CreateIssue {
        repo: TrackerRepo::parse("acme/widgets").unwrap(),
        title: Title::parse("Rounding in invoices").unwrap(),
        body: IssueBody::parse("").unwrap(),
    })
}

fn comment(id: u64) -> ActionPayload {
    ActionPayload::Comment(Comment {
        body: CommentBody::parse("Checked on staging.").unwrap(),
        marker: CommentMarker::close(ItemId(id)),
    })
}

fn close() -> ActionPayload {
    ActionPayload::Close(Close {
        reason: CloseReason::Completed,
        comment: None,
    })
}

fn action(id: u64, payload: ActionPayload, author: Option<MemberId>, state: ActionState) -> Action {
    on(ActionOn::Item(ItemId(7)), id, payload, author, state)
}

fn on(
    subject: ActionOn,
    id: u64,
    payload: ActionPayload,
    author: Option<MemberId>,
    state: ActionState,
) -> Action {
    Action {
        id: ActionId(id),
        on: subject,
        key: None,
        author,
        payload,
        logins: Vec::new(),
        state,
        attempts: 0,
        not_before: None,
        last_error: None,
        result: None,
        version: 1,
        created_at: at(0),
        updated_at: at(0),
    }
}

fn held_back(subject: &Action, on_item: &[Action]) -> Vec<ActionId> {
    blockers(subject, on_item)
        .into_iter()
        .map(|a| a.id)
        .collect()
}

#[test]
fn one_authors_comment_waiting_for_a_token_holds_back_only_that_authors_close() {
    let item = [
        action(1, create(), Some(BOB), ActionState::Done),
        action(2, ActionPayload::SetFields, Some(BOB), ActionState::Queued),
        action(3, comment(7), Some(ALICE), ActionState::WaitingForToken),
        action(4, comment(7), Some(BOB), ActionState::Queued),
        action(5, close(), Some(BOB), ActionState::Queued),
        action(6, close(), Some(ALICE), ActionState::Queued),
        action(
            7,
            ActionPayload::SetFields,
            Some(ALICE),
            ActionState::Queued,
        ),
    ];
    let waits: Vec<(u64, Vec<ActionId>)> = item
        .iter()
        .map(|subject| (subject.id.get(), held_back(subject, &item)))
        .collect();
    assert_eq!(
        waits,
        [
            (1, vec![]),
            (2, vec![]),
            (3, vec![]),
            (4, vec![]),
            (5, vec![ActionId(4)]),
            (6, vec![ActionId(3)]),
            (7, vec![]),
        ]
    );
}

#[test]
fn every_other_action_waits_for_the_items_unfinished_create_issue_and_not_for_a_finished_one() {
    for (state, waits) in [
        (ActionState::Held, true),
        (ActionState::WaitingForToken, true),
        (ActionState::Blocked, false),
    ] {
        let item = [
            action(1, create(), Some(ALICE), state),
            action(2, ActionPayload::SetFields, Some(BOB), ActionState::Queued),
            action(3, comment(7), Some(BOB), ActionState::Queued),
            action(4, close(), None, ActionState::Queued),
        ];
        for subject in &item[1..] {
            let expected = if waits { vec![ActionId(1)] } else { vec![] };
            assert_eq!(
                held_back(subject, &item),
                expected,
                "{:?} behind a create issue {state:?}",
                subject.payload.kind()
            );
        }
        assert_eq!(held_back(&item[0], &item), Vec::<ActionId>::new());
    }
}

fn target(number: u64) -> ActionOn {
    ActionOn::Target(ActionTarget {
        repo: TrackerRepo::parse("acme/widgets").unwrap(),
        number: IssueNumber::new(number).unwrap(),
    })
}

#[test]
fn an_action_on_a_pull_request_is_ordered_only_among_the_actions_of_that_pull_request() {
    let actions = [
        action(1, create(), Some(BOB), ActionState::Queued),
        on(target(7), 2, comment(7), Some(BOB), ActionState::Queued),
        on(target(8), 3, comment(7), Some(BOB), ActionState::Queued),
        on(target(7), 4, close(), Some(BOB), ActionState::Queued),
    ];
    assert_eq!(
        held_back(&actions[1], &actions),
        Vec::<ActionId>::new(),
        "an item's unopened issue holds back no action on a pull request"
    );
    assert_eq!(
        held_back(&actions[3], &actions),
        vec![ActionId(2)],
        "only the earlier comment on the same pull request"
    );
}

#[test]
fn a_close_waits_for_earlier_unfinished_comments_of_its_author_only() {
    let item = [
        action(1, comment(7), Some(BOB), ActionState::Blocked),
        action(2, close(), Some(BOB), ActionState::Queued),
        action(3, comment(7), Some(BOB), ActionState::Queued),
    ];
    assert_eq!(held_back(&item[1], &item), Vec::<ActionId>::new());
}

fn arrival(incoming: ActionKind, waiting: &[Action]) -> Arrival {
    incoming.rules().arrival(waiting)
}

#[test]
fn a_board_update_arriving_while_one_waits_is_dropped_and_one_waiting_for_a_token_gives_way() {
    let rows = [
        (ActionState::Queued, Arrival::Drop { into: ActionId(1) }),
        (ActionState::Running, Arrival::Insert { cancel: vec![] }),
        (
            ActionState::WaitingForToken,
            Arrival::Insert {
                cancel: vec![ActionId(1)],
            },
        ),
        (ActionState::Done, Arrival::Insert { cancel: vec![] }),
    ];
    for (state, expected) in rows {
        let waiting = [action(1, ActionPayload::SetFields, Some(ALICE), state)];
        assert_eq!(
            arrival(ActionKind::SetFields, &waiting),
            expected,
            "{state:?}"
        );
    }
    let a_comment_waits = [action(1, comment(7), Some(ALICE), ActionState::Queued)];
    assert_eq!(
        arrival(ActionKind::SetFields, &a_comment_waits),
        Arrival::Insert { cancel: vec![] }
    );
}

#[test]
fn comments_and_closes_never_merge() {
    for (kind, payload) in [
        (ActionKind::Comment, comment(7)),
        (ActionKind::Close, close()),
    ] {
        let waiting = [action(1, payload, Some(ALICE), ActionState::Queued)];
        assert_eq!(
            arrival(kind, &waiting),
            Arrival::Insert { cancel: vec![] },
            "{kind:?}"
        );
    }
}

#[test]
fn an_item_gets_one_unfinished_create_issue_at_most() {
    for (state, expected) in [
        (ActionState::Held, Arrival::Drop { into: ActionId(1) }),
        (ActionState::Blocked, Arrival::Insert { cancel: vec![] }),
    ] {
        let waiting = [action(1, create(), Some(ALICE), state)];
        assert_eq!(
            arrival(ActionKind::CreateIssue, &waiting),
            expected,
            "{state:?}"
        );
    }
}

#[test]
fn creating_an_issue_needs_its_repository_and_every_other_kind_needs_the_items_issue() {
    let rows = [
        (ActionKind::CreateIssue, Needs::Repository),
        (ActionKind::SetFields, Needs::Issue),
        (ActionKind::Comment, Needs::Issue),
        (ActionKind::Close, Needs::Issue),
        (ActionKind::AddIssueLabel, Needs::Issue),
    ];
    assert_eq!(rows.len(), ActionKind::ALL.len());
    for (kind, needs) in rows {
        assert_eq!(kind.rules().needs(), needs, "{kind:?}");
    }
}
