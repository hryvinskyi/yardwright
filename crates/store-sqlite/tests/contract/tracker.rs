//! The contract of what the store keeps for the outside tracker: the actions waiting to be done
//! there, each token's allowance and the writes made under it, the row yw last wrote for each
//! item, and where a reading of the tracker left off; and what the forge keeps: the pull requests
//! it read, the commit statuses it wrote, the tag of each branch's last comparison, each
//! repository's default branch and the commits holds name.

use super::*;

use yw_app::ports::{
    ComparedBranch, DefaultBranch, Etag, ForgePull, ResolvedCommit, SeenPull, WrittenStatus,
};
use yw_domain::commit::CommitSha;
use yw_domain::ids::ActionId;
use yw_domain::item::PullHead;
use yw_domain::pr_status::{PrState, StatusContext};
use yw_domain::run::foreign_line::ForeignLine;
use yw_domain::tracker::CommitStatus;
use yw_domain::tracker::{
    Action, ActionOn, ActionPayload, ActionState, ActionTarget, AllowanceLeft, BoardFieldName,
    Close, CloseReason, ColumnName, Comment, CommentBody, CommentKey, CommentMarker, CreateIssue,
    IssueBody, IssueNumber, NewAction, PullEnd, RowProjection, TokenAllowance, TrackerRepo,
    WrittenRow,
};

contract!(
    an_action_is_kept_whole_and_numbered_in_the_order_it_was_filed,
    an_action_changes_only_from_the_version_it_was_read_at,
    an_authors_unfinished_actions_are_read_without_the_finished_or_anyone_elses,
    an_action_of_no_item_or_no_member_fails_the_commit,
    an_action_written_in_a_transaction_that_is_dropped_is_never_kept,
    a_tokens_allowance_is_one_row_per_member_replaced_whole,
    writes_are_counted_per_member_from_an_instant_and_the_old_ones_pruned,
    the_row_last_written_for_an_item_is_kept_whole_and_replaced,
    a_cursor_is_kept_per_source_and_replaced,
    an_action_on_a_pull_request_is_found_by_its_key_and_a_second_of_that_key_is_refused,
    a_pull_request_seen_is_kept_whole_and_the_open_ones_of_a_repository_are_listed,
    the_heads_a_branch_was_merged_into_a_base_at_are_those_of_its_own_merged_pull_requests,
    a_status_written_is_kept_per_commit_and_context_replaced_forgotten_and_listed_from_an_instant,
    every_status_on_a_commit_is_forgotten_at_once_and_counted,
    a_comparisons_tag_is_kept_per_base_and_branch_and_the_branches_no_longer_measured_forgotten,
    a_default_branch_and_a_commit_a_hold_names_are_kept_per_project_and_replaced,
);

fn create() -> ActionPayload {
    ActionPayload::CreateIssue(CreateIssue {
        repo: TrackerRepo::parse("acme/widgets").unwrap(),
        title: Title::parse("Fix the invoice totals").unwrap(),
        body: IssueBody::parse("Totals round down.\n\n<!-- yw item 51 -->").unwrap(),
    })
}

fn comment() -> ActionPayload {
    ActionPayload::Comment(Comment {
        body: CommentBody::parse("Checked on staging.").unwrap(),
        marker: CommentMarker::close(FIRST),
    })
}

fn new(item: ItemId, author: Option<MemberId>, payload: ActionPayload, filed: i64) -> NewAction {
    NewAction {
        on: ActionOn::Item(item),
        key: None,
        author,
        payload,
        login: None,
        held: false,
        at: at(filed),
    }
}

async fn file(store: &Arc<dyn Store>, project: ProjectId, action: &NewAction) -> ActionId {
    let mut tx = store.begin().await.unwrap();
    let id = tx.insert_tracker_action(project, action).await.unwrap();
    tx.commit().await.unwrap();
    id
}

async fn read(store: &Arc<dyn Store>, project: ProjectId, id: ActionId) -> Action {
    let mut tx = store.read().await.unwrap();
    tx.tracker_action(project, id).await.unwrap().unwrap()
}

async fn an_action_is_kept_whole_and_numbered_in_the_order_it_was_filed(store: Arc<dyn Store>) {
    seed(&store).await;
    let intent = NewAction {
        login: Some(ExternalLogin::parse("alice-gh").unwrap()),
        held: true,
        ..new(FIRST, Some(ALICE), create(), 20)
    };
    let created = file(&store, A, &intent).await;
    let close = new(
        FIRST,
        None,
        ActionPayload::Close(Close {
            reason: CloseReason::NotPlanned,
            comment: Some(CommentBody::parse("Dropped as the same work as item 52.").unwrap()),
        }),
        21,
    );
    let closed = file(&store, A, &close).await;
    let commented = file(&store, A, &new(FIRST, Some(BOB), comment(), 22)).await;
    let elsewhere = file(
        &store,
        A,
        &new(SECOND, Some(BOB), ActionPayload::SetFields, 23),
    )
    .await;
    assert!(created < closed && closed < commented && commented < elsewhere);

    assert_eq!(
        read(&store, A, created).await,
        Action {
            id: created,
            on: ActionOn::Item(FIRST),
            key: None,
            author: Some(ALICE),
            payload: create(),
            logins: vec![ExternalLogin::parse("alice-gh").unwrap()],
            state: ActionState::Held,
            attempts: 0,
            not_before: None,
            last_error: None,
            result: None,
            version: 1,
            created_at: at(20),
            updated_at: at(20),
        }
    );
    let mut tx = store.read().await.unwrap();
    let on_first = tx.tracker_actions_of(A, FIRST).await.unwrap();
    let ids: Vec<ActionId> = on_first.iter().map(|action| action.id).collect();
    assert_eq!(ids, [created, closed, commented]);
    assert_eq!(on_first[1].author, None);
    assert_eq!(on_first[1].payload, close.payload);
    assert_eq!(on_first[1].state, ActionState::Queued);
    assert_eq!(tx.tracker_action(B, created).await.unwrap(), None);
    assert_eq!(tx.tracker_actions_of(B, FIRST).await.unwrap(), vec![]);
}

async fn an_action_changes_only_from_the_version_it_was_read_at(store: Arc<dyn Store>) {
    seed(&store).await;
    let id = file(&store, A, &new(FIRST, Some(BOB), comment(), 20)).await;
    let before = read(&store, A, id).await;
    let mut blocked = before.clone();
    blocked
        .block(at(30), "the issue is a pull request")
        .unwrap();
    blocked.attempts = 3;
    blocked.not_before = Some(at(40));
    blocked.result = Some("tried twice".to_owned());
    blocked.logins = ["bob-gh", "alice-gh"]
        .map(|login| ExternalLogin::parse(login).unwrap())
        .to_vec();

    let mut tx = store.begin().await.unwrap();
    assert!(
        tx.update_tracker_action(A, &blocked, before.version)
            .await
            .unwrap()
    );
    tx.commit().await.unwrap();
    assert_eq!(read(&store, A, id).await, blocked);

    let mut stale = before.clone();
    stale.cancel(at(50), "superseded").unwrap();
    let mut tx = store.begin().await.unwrap();
    assert!(
        !tx.update_tracker_action(A, &stale, before.version)
            .await
            .unwrap()
    );
    assert!(
        !tx.update_tracker_action(B, &blocked, blocked.version)
            .await
            .unwrap(),
        "an action of another project is not found"
    );
    tx.commit().await.unwrap();
    assert_eq!(read(&store, A, id).await, blocked);
}

async fn an_authors_unfinished_actions_are_read_without_the_finished_or_anyone_elses(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let mut ids = Vec::new();
    for state in ActionState::ALL {
        let id = file(&store, A, &new(FIRST, Some(ALICE), comment(), 20)).await;
        let mut action = read(&store, A, id).await;
        let version = action.version;
        action.state = state;
        let mut tx = store.begin().await.unwrap();
        assert!(tx.update_tracker_action(A, &action, version).await.unwrap());
        tx.commit().await.unwrap();
        if !state.is_finished() {
            ids.push(id);
        }
    }
    file(&store, A, &new(FIRST, Some(BOB), comment(), 21)).await;
    file(&store, A, &new(FIRST, None, comment(), 22)).await;
    file(&store, B, &new(GADGET, Some(DAVE), comment(), 23)).await;

    let mut tx = store.read().await.unwrap();
    let unfinished: Vec<ActionId> = tx
        .unfinished_tracker_actions_by(A, ALICE)
        .await
        .unwrap()
        .iter()
        .map(|action| action.id)
        .collect();
    assert_eq!(unfinished, ids);
    assert_eq!(
        tx.unfinished_tracker_actions_by(B, ALICE).await.unwrap(),
        vec![]
    );
}

async fn an_action_of_no_item_or_no_member_fails_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    for action in [
        new(ItemId(999), Some(ALICE), comment(), 20),
        new(FIRST, Some(MemberId(999)), comment(), 20),
        new(GADGET, Some(ALICE), comment(), 20),
    ] {
        let mut tx = store.begin().await.unwrap();
        tx.insert_tracker_action(A, &action).await.unwrap();
        assert!(tx.commit().await.is_err(), "{action:?}");
    }
    let mut tx = store.read().await.unwrap();
    assert_eq!(tx.tracker_actions_of(A, FIRST).await.unwrap(), vec![]);
}

async fn an_action_written_in_a_transaction_that_is_dropped_is_never_kept(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    tx.insert_tracker_action(A, &new(FIRST, Some(ALICE), comment(), 20))
        .await
        .unwrap();
    drop(tx);
    let mut tx = store.read().await.unwrap();
    assert_eq!(tx.tracker_actions_of(A, FIRST).await.unwrap(), vec![]);
}

async fn a_tokens_allowance_is_one_row_per_member_replaced_whole(store: Arc<dyn Store>) {
    seed(&store).await;
    let paused = TokenAllowance {
        paused_until: Some(at(600)),
        pause_repeats: 2,
        rest: AllowanceLeft {
            remaining: Some(4_100),
            reset_at: Some(at(3_600)),
        },
        graphql: AllowanceLeft {
            remaining: Some(900),
            reset_at: Some(at(1_800)),
        },
        ..TokenAllowance::fresh(ALICE)
    };
    let mut tx = store.begin().await.unwrap();
    tx.put_tracker_allowance(A, &paused).await.unwrap();
    tx.put_tracker_allowance(A, &TokenAllowance::fresh(BOB))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    assert_eq!(tx.tracker_allowance(A, ALICE).await.unwrap(), Some(paused));
    assert_eq!(
        tx.tracker_allowance(A, BOB).await.unwrap(),
        Some(TokenAllowance::fresh(BOB))
    );
    assert_eq!(tx.tracker_allowance(B, ALICE).await.unwrap(), None);
    drop(tx);

    let mut tx = store.begin().await.unwrap();
    tx.put_tracker_allowance(A, &TokenAllowance::fresh(ALICE))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = store.read().await.unwrap();
    assert_eq!(
        tx.tracker_allowance(A, ALICE).await.unwrap(),
        Some(TokenAllowance::fresh(ALICE))
    );
}

async fn writes_are_counted_per_member_from_an_instant_and_the_old_ones_pruned(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    for (project, member, written) in [
        (A, ALICE, 10),
        (A, ALICE, 20),
        (A, ALICE, 20),
        (A, ALICE, 30),
        (A, BOB, 30),
        (B, DAVE, 10),
        (B, DAVE, 30),
    ] {
        tx.record_tracker_write(project, member, at(written))
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    assert_eq!(tx.tracker_writes_since(A, ALICE, at(20)).await.unwrap(), 3);
    assert_eq!(tx.tracker_writes_since(A, BOB, at(0)).await.unwrap(), 1);
    assert_eq!(tx.prune_tracker_writes(A, at(20)).await.unwrap(), 1);
    tx.commit().await.unwrap();
    let mut tx = store.read().await.unwrap();
    assert_eq!(tx.tracker_writes_since(A, ALICE, at(0)).await.unwrap(), 3);
    assert_eq!(
        tx.tracker_writes_since(B, DAVE, at(0)).await.unwrap(),
        2,
        "another project's writes are its own retention's"
    );
}

fn written(column: Option<&str>, value: Option<&str>, at_: i64, adopted: bool) -> WrittenRow {
    WrittenRow {
        item: FIRST,
        row: RowProjection {
            column: column.map(|text| ColumnName::parse(text).unwrap()),
            fields: vec![
                (
                    BoardFieldName::parse("Severity").unwrap(),
                    value.map(ToOwned::to_owned),
                ),
                (BoardFieldName::parse("Module").unwrap(), None),
            ],
        },
        at: at(at_),
        adopted,
    }
}

async fn the_row_last_written_for_an_item_is_kept_whole_and_replaced(store: Arc<dyn Store>) {
    seed(&store).await;
    let adopted = written(Some("In progress"), Some("S2"), 30, true);
    let mut tx = store.begin().await.unwrap();
    tx.put_tracker_row(A, &adopted).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = store.read().await.unwrap();
    assert_eq!(tx.tracker_row(A, FIRST).await.unwrap(), Some(adopted));
    assert_eq!(tx.tracker_row(A, SECOND).await.unwrap(), None);
    assert_eq!(tx.tracker_row(B, FIRST).await.unwrap(), None);
    drop(tx);

    let replaced = written(None, None, 40, false);
    let mut tx = store.begin().await.unwrap();
    tx.put_tracker_row(A, &replaced).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = store.read().await.unwrap();
    assert_eq!(tx.tracker_row(A, FIRST).await.unwrap(), Some(replaced));
}

async fn a_cursor_is_kept_per_source_and_replaced(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    tx.put_tracker_cursor(A, "issues:acme/widgets", "2026-12-14T10:00:00Z", at(10))
        .await
        .unwrap();
    tx.put_tracker_cursor(A, "comments:acme/widgets", "4411", at(10))
        .await
        .unwrap();
    tx.put_tracker_cursor(A, "issues:acme/widgets", "2026-12-14T11:00:00Z", at(20))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = store.read().await.unwrap();
    assert_eq!(
        tx.tracker_cursor(A, "issues:acme/widgets").await.unwrap(),
        Some("2026-12-14T11:00:00Z".to_owned())
    );
    assert_eq!(
        tx.tracker_cursor(A, "comments:acme/widgets").await.unwrap(),
        Some("4411".to_owned())
    );
    assert_eq!(
        tx.tracker_cursor(B, "issues:acme/widgets").await.unwrap(),
        None
    );
}

fn pull_request(number: u64) -> ActionTarget {
    ActionTarget {
        repo: TrackerRepo::parse("acme/widgets").unwrap(),
        number: IssueNumber::new(number).unwrap(),
    }
}

fn keyed(target: ActionTarget, key: &str, filed: i64) -> NewAction {
    let key = CommentKey::parse(key).unwrap();
    NewAction {
        on: ActionOn::Target(target),
        key: Some(key.clone()),
        author: Some(ALICE),
        payload: ActionPayload::Comment(Comment {
            body: CommentBody::parse("Shipped in release 7.").unwrap(),
            marker: CommentMarker::keyed(&key),
        }),
        login: None,
        held: false,
        at: at(filed),
    }
}

async fn an_action_on_a_pull_request_is_found_by_its_key_and_a_second_of_that_key_is_refused(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let first = keyed(pull_request(7), "release-7", 20);
    let id = file(&store, A, &first).await;
    file(&store, A, &keyed(pull_request(8), "release-8", 21)).await;
    file(&store, A, &new(FIRST, Some(ALICE), comment(), 22)).await;

    let mut tx = store.read().await.unwrap();
    let found = tx
        .tracker_action_by_key(A, &CommentKey::parse("release-7").unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.id, id);
    assert_eq!(found.on, ActionOn::Target(pull_request(7)));
    assert_eq!(found.key, first.key);
    assert_eq!(found.payload, first.payload);
    let on_seven: Vec<ActionId> = tx
        .tracker_actions_on_target(A, &pull_request(7))
        .await
        .unwrap()
        .iter()
        .map(|action| action.id)
        .collect();
    assert_eq!(on_seven, [id]);
    assert_eq!(
        tx.tracker_action_by_key(B, &CommentKey::parse("release-7").unwrap())
            .await
            .unwrap(),
        None
    );
    drop(tx);

    let mut tx = store.begin().await.unwrap();
    assert!(
        matches!(
            tx.insert_tracker_action(A, &keyed(pull_request(9), "release-7", 30))
                .await,
            Err(StoreError::Duplicate)
        ),
        "a key names one action of a project"
    );
}

fn seen(number: u64, end: Option<PullEnd>, repo: &str) -> SeenPull {
    SeenPull {
        pull: ForgePull {
            repo: TrackerRepo::parse(repo).unwrap(),
            number: IssueNumber::new(number).unwrap(),
            title: Some(ForeignLine::of("Round refunds (#42)")),
            end,
            draft: false,
            merged_at: (end == Some(PullEnd::Merged)).then(|| at(40)),
            updated_at: at(40),
            author: Some(ExternalLogin::parse("bob-gh").unwrap()),
            head_ref: "bob/42-refunds".to_owned(),
            head_sha: CommitSha::parse(&format!("{number:040x}")).unwrap(),
            head_repo: Some(TrackerRepo::parse(repo).unwrap()),
            base_ref: "main".to_owned(),
        },
        etag: Some(Etag::parse("W/\"abc\"").unwrap()),
        reported: end,
        mergeable_told: Some(false),
        recorded: true,
    }
}

async fn a_pull_request_seen_is_kept_whole_and_the_open_ones_of_a_repository_are_listed(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let open = seen(9, None, "acme/widgets");
    let mut undated = seen(14, Some(PullEnd::Merged), "acme/widgets");
    undated.pull.merged_at = None;
    undated.pull.updated_at = at(41);
    let mut tx = store.begin().await.unwrap();
    for pull in [
        undated,
        seen(12, None, "acme/widgets"),
        open.clone(),
        seen(10, Some(PullEnd::Merged), "acme/widgets"),
        seen(11, Some(PullEnd::Closed), "acme/widgets"),
        seen(13, None, "acme/gadgets"),
    ] {
        tx.put_forge_pull(A, &pull).await.unwrap();
    }
    tx.commit().await.unwrap();

    let widgets = TrackerRepo::parse("acme/widgets").unwrap();
    let mut tx = store.read().await.unwrap();
    assert_eq!(
        tx.forge_pull(A, &widgets, IssueNumber::new(9).unwrap())
            .await
            .unwrap(),
        Some(open.clone())
    );
    let listed: Vec<u64> = tx
        .open_forge_pulls(A, &widgets)
        .await
        .unwrap()
        .iter()
        .map(|seen| seen.pull.number.get())
        .collect();
    assert_eq!(listed, [9, 12]);
    assert_eq!(tx.open_forge_pulls(B, &widgets).await.unwrap(), vec![]);

    let of = |repo, number| {
        let repo = TrackerRepo::parse(repo).unwrap();
        (repo, IssueNumber::new(number).unwrap())
    };
    let asked = BTreeSet::from([
        of("acme/widgets", 9),
        of("acme/widgets", 10),
        of("acme/widgets", 11),
        of("acme/widgets", 13),
        of("acme/widgets", 14),
        of("acme/gadgets", 13),
    ]);
    let head = |repo, number: u64, merged_at| {
        let (repo, number_of) = of(repo, number);
        let commit = CommitSha::parse(&format!("{number:040x}")).unwrap();
        (repo, number_of, PullHead { commit, merged_at })
    };
    assert_eq!(
        tx.forge_heads(A, &asked).await.unwrap(),
        [
            head("acme/gadgets", 13, None),
            head("acme/widgets", 9, None),
            head("acme/widgets", 10, Some(at(40))),
            head("acme/widgets", 14, Some(at(41))),
        ],
        "the ones asked for that are open or merged"
    );
    assert_eq!(tx.forge_heads(B, &asked).await.unwrap(), vec![]);
    drop(tx);

    let mut merged = seen(9, Some(PullEnd::Merged), "acme/widgets");
    merged.pull.title = None;
    let mut tx = store.begin().await.unwrap();
    tx.put_forge_pull(A, &merged).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = store.read().await.unwrap();
    assert_eq!(
        tx.forge_pull(A, &widgets, IssueNumber::new(9).unwrap())
            .await
            .unwrap(),
        Some(merged)
    );
}

async fn the_heads_a_branch_was_merged_into_a_base_at_are_those_of_its_own_merged_pull_requests(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let of = |number, change: fn(&mut ForgePull)| {
        let mut merged = seen(number, Some(PullEnd::Merged), "acme/widgets");
        change(&mut merged.pull);
        merged
    };
    let mut tx = store.begin().await.unwrap();
    for pull in [
        of(12, |_| {}),
        of(9, |_| {}),
        of(13, |pull| pull.base_ref = "release".to_owned()),
        of(14, |pull| pull.head_ref = "bob/43-totals".to_owned()),
        of(15, |pull| {
            pull.head_repo = Some(TrackerRepo::parse("dave/widgets").unwrap());
        }),
        of(16, |pull| pull.head_repo = None),
        seen(10, None, "acme/widgets"),
        seen(11, Some(PullEnd::Closed), "acme/widgets"),
        seen(17, Some(PullEnd::Merged), "acme/gadgets"),
    ] {
        tx.put_forge_pull(A, &pull).await.unwrap();
    }
    tx.put_forge_pull(B, &of(18, |_| {})).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    let heads = tx
        .merged_forge_heads(
            A,
            &TrackerRepo::parse("acme/widgets").unwrap(),
            &ComparedBranch {
                base: BranchName::parse("main").unwrap(),
                branch: BranchName::parse("bob/42-refunds").unwrap(),
            },
        )
        .await
        .unwrap();

    assert_eq!(
        heads,
        [9, 12].map(|number: u64| sha(&format!("{number:040x}")))
    );
}

fn sha(text: &str) -> CommitSha {
    CommitSha::parse(text).unwrap()
}

fn written_status(
    repo: &str,
    commit: &str,
    context: &str,
    state: PrState,
    second: i64,
) -> WrittenStatus {
    WrittenStatus {
        repo: TrackerRepo::parse(repo).unwrap(),
        sha: sha(commit),
        status: CommitStatus {
            state,
            description: format!("{state:?} at {second}"),
            context: StatusContext::parse(context).unwrap(),
        },
        written_at: at(second),
    }
}

async fn a_status_written_is_kept_per_commit_and_context_replaced_forgotten_and_listed_from_an_instant(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let first = written_status("acme/widgets", "aaaa1111", "dibs", PrState::Success, 10);
    let other_context = written_status("acme/widgets", "aaaa1111", "deploy", PrState::Failure, 20);
    let replaced = written_status("acme/widgets", "aaaa1111", "dibs", PrState::Failure, 30);
    let mut tx = store.begin().await.unwrap();
    for written in [
        &first,
        &other_context,
        &written_status("acme/widgets", "bbbb2222", "dibs", PrState::Success, 15),
        &written_status("acme/gadgets", "aaaa1111", "dibs", PrState::Success, 15),
    ] {
        tx.put_forge_status(A, written).await.unwrap();
    }
    tx.put_forge_status(B, &first).await.unwrap();
    tx.put_forge_status(A, &replaced).await.unwrap();
    tx.commit().await.unwrap();

    let widgets = TrackerRepo::parse("acme/widgets").unwrap();
    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.forge_statuses_on(A, &widgets, &sha("aaaa1111"))
            .await
            .unwrap(),
        vec![other_context.status.clone(), replaced.status.clone()],
        "one status per context, the last written, by context"
    );
    let since: Vec<i64> = tx
        .forge_statuses_since(A, at(20))
        .await
        .unwrap()
        .iter()
        .map(|kept| (kept.written_at - at(0)).whole_seconds())
        .collect();
    assert_eq!(since, [20, 30], "oldest first, from the instant on");
    tx.forget_forge_status(A, &widgets, &sha("aaaa1111"), &replaced.status.context)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = store.read().await.unwrap();
    assert_eq!(
        tx.forge_statuses_on(A, &widgets, &sha("aaaa1111"))
            .await
            .unwrap(),
        vec![other_context.status.clone()]
    );
    assert_eq!(
        tx.forge_statuses_on(B, &widgets, &sha("aaaa1111"))
            .await
            .unwrap(),
        vec![first.status]
    );
}

async fn every_status_on_a_commit_is_forgotten_at_once_and_counted(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    for (project, written) in [
        (
            A,
            written_status("acme/widgets", "aaaa1111", "dibs", PrState::Failure, 10),
        ),
        (
            A,
            written_status("acme/widgets", "aaaa1111", "deploy", PrState::Success, 11),
        ),
        (
            A,
            written_status("acme/widgets", "bbbb2222", "dibs", PrState::Success, 12),
        ),
        (
            A,
            written_status("acme/gadgets", "aaaa1111", "dibs", PrState::Success, 13),
        ),
        (
            B,
            written_status("acme/widgets", "aaaa1111", "dibs", PrState::Success, 14),
        ),
    ] {
        tx.put_forge_status(project, &written).await.unwrap();
    }
    tx.commit().await.unwrap();

    let widgets = TrackerRepo::parse("acme/widgets").unwrap();
    let gadgets = TrackerRepo::parse("acme/gadgets").unwrap();
    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.forget_forge_statuses_on(A, &widgets, &sha("aaaa1111"))
            .await
            .unwrap(),
        2,
        "every context on the commit"
    );
    tx.commit().await.unwrap();
    let mut tx = store.read().await.unwrap();
    assert!(
        tx.forge_statuses_on(A, &widgets, &sha("aaaa1111"))
            .await
            .unwrap()
            .is_empty()
    );
    for (project, repo, commit) in [
        (A, &widgets, "bbbb2222"),
        (A, &gadgets, "aaaa1111"),
        (B, &widgets, "aaaa1111"),
    ] {
        assert_eq!(
            tx.forge_statuses_on(project, repo, &sha(commit))
                .await
                .unwrap()
                .len(),
            1,
            "{project:?} {repo} {commit}"
        );
    }
}

fn compared(base: &str, branch: &str) -> ComparedBranch {
    ComparedBranch {
        base: BranchName::parse(base).unwrap(),
        branch: BranchName::parse(branch).unwrap(),
    }
}

async fn a_comparisons_tag_is_kept_per_base_and_branch_and_the_branches_no_longer_measured_forgotten(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let widgets = TrackerRepo::parse("acme/widgets").unwrap();
    let gadgets = TrackerRepo::parse("acme/gadgets").unwrap();
    let tag = |text: &str| Etag::parse(text).unwrap();
    let mut tx = store.begin().await.unwrap();
    tx.put_forge_comparison(A, &widgets, &compared("main", "bob/1"), &tag("W/\"1\""))
        .await
        .unwrap();
    tx.put_forge_comparison(A, &widgets, &compared("main", "bob/1"), &tag("W/\"2\""))
        .await
        .unwrap();
    tx.put_forge_comparison(A, &widgets, &compared("release", "bob/1"), &tag("W/\"3\""))
        .await
        .unwrap();
    tx.put_forge_comparison(A, &widgets, &compared("main", "alice/2"), &tag("W/\"4\""))
        .await
        .unwrap();
    tx.put_forge_comparison(A, &gadgets, &compared("main", "alice/2"), &tag("W/\"5\""))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.forge_comparison(A, &widgets, &compared("main", "bob/1"))
            .await
            .unwrap(),
        Some(tag("W/\"2\""))
    );
    assert_eq!(
        tx.forge_comparison(B, &widgets, &compared("main", "bob/1"))
            .await
            .unwrap(),
        None
    );
    tx.forget_forge_comparisons_except(A, &widgets, &[compared("main", "bob/1")])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = store.read().await.unwrap();
    assert_eq!(
        tx.forge_comparison(A, &widgets, &compared("main", "bob/1"))
            .await
            .unwrap(),
        Some(tag("W/\"2\""))
    );
    for (repo, gone) in [
        (&widgets, compared("release", "bob/1")),
        (&widgets, compared("main", "alice/2")),
    ] {
        assert_eq!(
            tx.forge_comparison(A, repo, &gone).await.unwrap(),
            None,
            "{gone:?}"
        );
    }
    assert_eq!(
        tx.forge_comparison(A, &gadgets, &compared("main", "alice/2"))
            .await
            .unwrap(),
        Some(tag("W/\"5\"")),
        "another repository's are kept"
    );
}

async fn a_default_branch_and_a_commit_a_hold_names_are_kept_per_project_and_replaced(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let widgets = TrackerRepo::parse("acme/widgets").unwrap();
    let main = DefaultBranch {
        name: BranchName::parse("main").unwrap(),
        etag: Some(Etag::parse("W/\"1\"").unwrap()),
    };
    let trunk = DefaultBranch {
        name: BranchName::parse("trunk").unwrap(),
        etag: None,
    };
    let resolved = ResolvedCommit {
        repo: widgets.clone(),
        sha: sha("abc1234000000000000000000000000000000000"),
    };
    let mut tx = store.begin().await.unwrap();
    tx.put_forge_default_branch(A, &widgets, &main)
        .await
        .unwrap();
    tx.put_forge_default_branch(B, &widgets, &main)
        .await
        .unwrap();
    tx.put_forge_default_branch(A, &widgets, &trunk)
        .await
        .unwrap();
    tx.put_forge_commit(A, &sha("abc1234"), &resolved)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    assert_eq!(
        tx.forge_default_branch(A, &widgets).await.unwrap(),
        Some(trunk)
    );
    assert_eq!(
        tx.forge_default_branch(B, &widgets).await.unwrap(),
        Some(main)
    );
    assert_eq!(
        tx.forge_commit(A, &sha("abc1234")).await.unwrap(),
        Some(resolved)
    );
    assert_eq!(tx.forge_commit(B, &sha("abc1234")).await.unwrap(), None);
    assert_eq!(tx.forge_commit(A, &sha("abc12345")).await.unwrap(), None);
}
