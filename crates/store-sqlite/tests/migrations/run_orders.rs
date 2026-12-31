use time::OffsetDateTime;

use yw_domain::ids::RunOrderId;
use yw_domain::radar::BranchName;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::order::{ItemDigest, OrderState, RunOrder, Wanted};
use yw_domain::run::pipeline::PipelineName;
use yw_domain::run::{RunKey, RunReason};
use yw_domain::session::{CheckoutToken, HostName};

use super::*;

#[tokio::test]
async fn a_run_reported_before_machines_were_named_is_read_without_one() {
    let rows = format!(
        "{}\n\
         INSERT INTO runs (project_id, run, member_id, seq, state, held_up, round, started_at, \
             reported_at) VALUES (1, 'r-0123456789ab', 11, 1, 'implementing', 0, 1, 10, 11);\n\
         INSERT INTO run_items (project_id, run, position, item_id) \
             VALUES (1, 'r-0123456789ab', 0, 51);",
        items_at_first_schema(&["gh:acme/widgets#7"])
    );
    let (_dir, path) = database_at(33, &rows).await;
    let store = open(&path).await.unwrap();
    let mut tx = store.begin().await.unwrap();
    let key = RunKey::parse("r-0123456789ab").unwrap();
    let run = tx.reported_run(ProjectId(1), &key).await.unwrap().unwrap();
    assert_eq!(run.report.machine, None);
}

#[tokio::test]
async fn what_was_asked_before_a_base_could_be_brought_in_is_kept_and_that_can_be_asked_beside_it()
{
    let rows = format!(
        "{}\n\
         INSERT INTO runs (project_id, run, member_id, seq, state, held_up, round, started_at, \
             reported_at) VALUES (1, 'r-0123456789ab', 11, 1, 'waiting_for_person', 0, 1, 10, 11);\n\
         INSERT INTO run_orders (id, project_id, member_id, listener, host, kind, run, areas, \
             placed_at) VALUES (7, 1, 11, '{}', 'alice-mac', 'resume', 'r-0123456789ab', '[]', 12);",
        items_at_first_schema(&["gh:acme/widgets#7"]),
        "a".repeat(32),
    );
    let (_dir, path) = database_at(40, &rows).await;
    let store = open(&path).await.unwrap();
    let mut tx = store.begin().await.unwrap();
    let kept = tx.run_orders_of(ProjectId(1), MemberId(11)).await.unwrap();
    let run = RunKey::parse("r-0123456789ab").unwrap();
    let [resume] = &kept[..] else {
        panic!("{kept:?}");
    };
    assert_eq!(resume.wanted, Wanted::Resume { run: run.clone() });
    let beside = RunOrder {
        id: RunOrderId(8),
        wanted: Wanted::BringInBase { run },
        ..resume.clone()
    };
    tx.save_run_order(ProjectId(1), &beside).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn what_was_said_and_asked_before_pipelines_were_named_is_read_without_one() {
    let rows = format!(
        "{}\n\
         INSERT INTO run_listeners (project_id, member_id, checkout, machine, host, repository, \
             room, resting, seen_at) \
             VALUES (1, 11, '{checkout}', '{machine}', 'alice-mac', 'web', 2, '[]', 12);\n\
         INSERT INTO run_orders (id, project_id, member_id, listener, host, kind, item_id, areas, \
             seen, placed_at, profile) \
             VALUES (7, 1, 11, '{checkout}', 'alice-mac', 'start', 51, '[]', '{seen}', 12, 'quick');",
        items_at_first_schema(&["gh:acme/widgets#7"]),
        checkout = "a".repeat(32),
        machine = "b".repeat(32),
        seen = "d".repeat(64),
    );
    let (_dir, path) = database_at(48, &rows).await;
    let store = open(&path).await.unwrap();
    let mut tx = store.begin().await.unwrap();
    let (project, alice) = (ProjectId(1), MemberId(11));
    let heard = tx.run_listeners_of(project, alice).await.unwrap();
    let [listener] = &heard[..] else {
        panic!("{heard:?}");
    };
    assert_eq!(listener.pipelines, None);
    assert!(!listener.shows_setup && !listener.takes_commands && !listener.names_files);
    assert!(!listener.begins_from && !listener.ends_and_checks);
    assert_eq!(listener.version, None);
    assert!(listener.answer_only.is_empty());
    assert!(!listener.keeps_candidates);
    let kept = tx.run_orders_of(project, alice).await.unwrap();
    let [start] = &kept[..] else {
        panic!("{kept:?}");
    };
    let Wanted::Start {
        profile, pipeline, ..
    } = &start.wanted
    else {
        panic!("{start:?}");
    };
    assert_eq!(profile.as_ref().map(ProfileName::as_str), Some("quick"));
    assert_eq!(*pipeline, None);
}

#[tokio::test]
async fn an_order_of_every_kind_stands_as_it_was_once_a_run_can_begin_from_elsewhere() {
    let run = "r-0123456789ab";
    let rows = format!(
        "{items}\n\
         INSERT INTO runs (project_id, run, member_id, seq, state, held_up, round, started_at, \
             reported_at) VALUES (1, '{run}', 11, 1, 'waiting_for_person', 0, 1, 10, 11);\n\
         INSERT INTO run_orders (id, project_id, member_id, listener, host, kind, item_id, run, \
             areas, seen, placed_at, taken_at, made_run, refused_at, why, base, profile, pipeline) \
         VALUES \
             (1, 1, 11, '{to}', 'alice-mac', 'start', 51, NULL, '[\"web:orders\"]', '{seen}', 21, \
              31, 'r-ba9876543210', NULL, NULL, 'release', 'quick', 'plan'), \
             (2, 1, 11, '{to}', 'alice-mac', 'stop', NULL, '{run}', '[]', NULL, 22, \
              NULL, NULL, 32, 'It is over', NULL, NULL, NULL), \
             (3, 1, 11, '{to}', 'alice-mac', 'resume', NULL, '{run}', '[]', NULL, 23, \
              33, NULL, NULL, NULL, NULL, NULL, NULL), \
             (4, 1, 11, '{to}', 'alice-mac', 'bring_in_base', NULL, '{run}', '[]', NULL, 24, \
              NULL, NULL, NULL, NULL, NULL, NULL, NULL);",
        items = items_at_first_schema(&["gh:acme/widgets#7"]),
        to = "a".repeat(32),
        seen = "d".repeat(64),
    );
    let (_dir, path) = database_at(62, &rows).await;
    let at = |nanos| OffsetDateTime::from_unix_timestamp_nanos(nanos).unwrap();
    let run = RunKey::parse(run).unwrap();
    let order = |id: u64, wanted, state| RunOrder {
        id: RunOrderId(id),
        member: MemberId(11),
        listener: CheckoutToken::parse(&"a".repeat(32)).unwrap(),
        host: HostName::parse("alice-mac").unwrap(),
        wanted,
        placed_at: at(20 + i128::from(id)),
        state,
    };
    let start = Wanted::Start {
        item: ItemId(51),
        areas: [QualifiedArea::parse("web:orders").unwrap()].into(),
        seen: ItemDigest::parse(&"d".repeat(64)).unwrap(),
        base: Some(BranchName::parse("release").unwrap()),
        profile: Some(ProfileName::parse("quick").unwrap()),
        pipeline: Some(PipelineName::parse("plan").unwrap()),
        from: None,
        branch: None,
        opens: None,
    };
    let begun = OrderState::Taken {
        at: at(31),
        run: Some(RunKey::parse("r-ba9876543210").unwrap()),
    };
    let refused = OrderState::Refused {
        at: at(32),
        why: RunReason::parse("It is over").unwrap(),
    };
    let taken = OrderState::Taken {
        at: at(33),
        run: None,
    };
    let waiting = OrderState::Waiting;
    let before = [
        order(1, start, begun),
        order(2, Wanted::Stop { run: run.clone() }, refused),
        order(3, Wanted::Resume { run: run.clone() }, taken),
        order(4, Wanted::BringInBase { run: run.clone() }, waiting.clone()),
    ];
    let store = open(&path).await.unwrap();
    let mut tx = store.begin().await.unwrap();
    let kept = tx.run_orders_of(ProjectId(1), MemberId(11)).await.unwrap();
    assert_eq!(kept, before);
    let beside = order(5, Wanted::Publish { run }, waiting);
    tx.save_run_order(ProjectId(1), &beside).await.unwrap();
    tx.commit().await.unwrap();
}
