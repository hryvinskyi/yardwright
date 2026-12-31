use std::path::PathBuf;

use time::{Duration, OffsetDateTime};
use yw_app::records::{BotMessage, ChannelRecord, ChannelState, RunQuestionDelivery};
use yw_domain::ids::HoldId;
use yw_domain::notify::{ChannelAddress, ChannelKind};

use super::*;

const PROJECT: ProjectId = ProjectId(1);
const ALICE: MemberId = MemberId(11);
const BOB: MemberId = MemberId(12);
const ITEM: ItemId = ItemId(51);
const HOLD: HoldId = HoldId(71);
const TELEGRAM: ChannelKind = ChannelKind::Telegram;
const EMAIL: ChannelKind = ChannelKind::Email;
const SENT: BotMessage = BotMessage { bot: 900, id: 44 };

fn stamp(n: i64) -> OffsetDateTime {
    OffsetDateTime::UNIX_EPOCH + Duration::seconds(n)
}

async fn old_fixture() -> (TempDir, PathBuf) {
    let rows = format!(
        "{}\n
         INSERT INTO members (project_id,id,handle,display_name,role,created_at)
             VALUES (1,12,'bob','Bob','member',0);
         INSERT INTO item_holds (project_id,id,item_id,kind,text,set_by,set_at,source_key)
             VALUES (1,71,51,'{{\"kind\":\"needs_person\"}}','Run waits',11,0, char(31) || 'run-question:11:51:r-a:1');
         INSERT INTO notify_channels (project_id, member_id, kind, state, address, at, created_at)
             VALUES (1,11,'telegram','confirmed','12345',1000000000,0),
                    (1,11,'email','confirmed','alice@example.com',1000000000,0),
                    (1,12,'telegram','confirmed','54321',1000000000,0);",
        items_at_first_schema(&["gh:acme/widgets#7"])
    );
    database_at(31, &rows).await
}

fn delivery() -> RunQuestionDelivery {
    RunQuestionDelivery {
        member: ALICE,
        hold: HOLD,
        kind: TELEGRAM,
        confirmed_at: stamp(1),
        attempts: 1,
        next_try: stamp(4),
        sent: false,
        message: None,
    }
}

#[tokio::test]
async fn opted_in_delivery_keeps_its_progress_and_goes_with_its_hold() {
    let (_dir, path) = old_fixture().await;
    let store = open(&path).await.unwrap();
    let mut tx = store.begin().await.unwrap();
    assert_eq!(tx.channels_of(PROJECT, ALICE).await.unwrap().len(), 2);
    assert!(tx.run_question_opt_ins(PROJECT).await.unwrap().is_empty());
    assert!(
        !tx.run_question_telegram_pending_any_project()
            .await
            .unwrap()
    );
    let first = delivery();
    assert!(!tx.put_run_question_delivery(PROJECT, &first).await.unwrap());
    assert!(
        !tx.set_run_question_opt_in(PROJECT, ALICE, ChannelKind::Slack, true)
            .await
            .unwrap()
    );
    assert!(
        tx.set_run_question_opt_in(PROJECT, ALICE, TELEGRAM, true)
            .await
            .unwrap()
    );
    assert!(
        !tx.set_run_question_opt_in(PROJECT, ALICE, TELEGRAM, true)
            .await
            .unwrap()
    );
    assert!(
        tx.set_run_question_opt_in(PROJECT, BOB, TELEGRAM, true)
            .await
            .unwrap()
    );
    assert!(
        !tx.put_run_question_delivery(
            PROJECT,
            &RunQuestionDelivery {
                member: BOB,
                ..first.clone()
            }
        )
        .await
        .unwrap()
    );

    assert!(tx.put_run_question_delivery(PROJECT, &first).await.unwrap());
    assert!(!tx.put_run_question_delivery(PROJECT, &first).await.unwrap());
    let reserved = RunQuestionDelivery {
        attempts: 2,
        next_try: stamp(30),
        ..first.clone()
    };
    assert!(
        tx.put_run_question_delivery(PROJECT, &reserved)
            .await
            .unwrap()
    );
    assert!(!tx.put_run_question_delivery(PROJECT, &first).await.unwrap());
    let sent = RunQuestionDelivery {
        attempts: 2,
        next_try: stamp(5),
        message: Some(SENT),
        sent: true,
        ..first.clone()
    };
    assert!(tx.put_run_question_delivery(PROJECT, &sent).await.unwrap());
    assert!(!tx.put_run_question_delivery(PROJECT, &sent).await.unwrap());
    assert!(!tx.put_run_question_delivery(PROJECT, &first).await.unwrap());
    assert!(
        tx.run_question_telegram_pending_any_project()
            .await
            .unwrap()
    );
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.run_question_delivery(PROJECT, ALICE, HOLD, TELEGRAM)
            .await
            .unwrap(),
        Some(sent.clone())
    );
    assert_eq!(
        tx.run_question_telegram_reply(PROJECT, ALICE, stamp(1), SENT)
            .await
            .unwrap(),
        Some(sent)
    );
    assert!(
        tx.run_question_telegram_reply(PROJECT, BOB, stamp(1), SENT)
            .await
            .unwrap()
            .is_none()
    );
    let of_another_bot = BotMessage { bot: 901, ..SENT };
    assert!(
        tx.run_question_telegram_reply(PROJECT, ALICE, stamp(1), of_another_bot)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        tx.run_question_telegram_reply(PROJECT, ALICE, stamp(2), SENT)
            .await
            .unwrap()
            .is_none()
    );

    let mut item = tx.item_state(PROJECT, ITEM).await.unwrap().unwrap();
    item.holds.clear();
    tx.save_item_state(PROJECT, &item).await.unwrap();
    assert!(
        tx.run_question_telegram_reply(PROJECT, ALICE, stamp(1), SENT)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        !tx.run_question_telegram_pending_any_project()
            .await
            .unwrap()
    );
    assert!(!tx.put_run_question_delivery(PROJECT, &first).await.unwrap());
    assert_eq!(
        tx.sent_batches_since(PROJECT, ALICE, TELEGRAM, stamp(0))
            .await
            .unwrap(),
        vec![stamp(5)]
    );
    tx.delete_settled_notifications_before(PROJECT, stamp(6))
        .await
        .unwrap();
    assert!(
        tx.sent_batches_since(PROJECT, ALICE, TELEGRAM, stamp(0))
            .await
            .unwrap()
            .is_empty()
    );
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn replacing_the_channel_invalidates_old_replies_and_requires_a_new_opt_in() {
    let (_dir, path) = old_fixture().await;
    let store = open(&path).await.unwrap();
    let mut tx = store.begin().await.unwrap();
    assert!(
        tx.set_run_question_opt_in(PROJECT, ALICE, TELEGRAM, true)
            .await
            .unwrap()
    );
    assert!(
        tx.set_run_question_opt_in(PROJECT, ALICE, EMAIL, true)
            .await
            .unwrap()
    );
    let sent = RunQuestionDelivery {
        sent: true,
        message: Some(SENT),
        ..delivery()
    };
    assert!(tx.put_run_question_delivery(PROJECT, &sent).await.unwrap());
    let before = tx
        .channels_of(PROJECT, ALICE)
        .await
        .unwrap()
        .into_iter()
        .find(|c| c.kind == TELEGRAM)
        .unwrap();
    tx.put_channel(PROJECT, &before).await.unwrap();
    assert!(
        tx.run_question_telegram_pending_any_project()
            .await
            .unwrap()
    );

    let after = ChannelRecord {
        state: ChannelState::Confirmed {
            address: ChannelAddress::parse(TELEGRAM, "67890").unwrap(),
            at: stamp(3),
            signs_in: false,
        },
        created_at: stamp(2),
        ..before
    };
    tx.put_channel(PROJECT, &after).await.unwrap();
    assert_eq!(
        tx.run_question_opt_ins(PROJECT).await.unwrap(),
        vec![(ALICE, EMAIL)]
    );
    assert!(
        tx.run_question_telegram_reply(PROJECT, ALICE, stamp(1), SENT)
            .await
            .unwrap()
            .is_none()
    );
    assert!(!tx.put_run_question_delivery(PROJECT, &sent).await.unwrap());
    assert!(
        tx.set_run_question_opt_in(PROJECT, ALICE, TELEGRAM, true)
            .await
            .unwrap()
    );
    assert!(!tx.put_run_question_delivery(PROJECT, &sent).await.unwrap());
    let rebound = RunQuestionDelivery {
        confirmed_at: stamp(3),
        ..sent
    };
    assert!(
        tx.put_run_question_delivery(PROJECT, &rebound)
            .await
            .unwrap()
    );
    assert!(tx.delete_channel(PROJECT, ALICE, TELEGRAM).await.unwrap());
    assert!(
        !tx.run_question_telegram_pending_any_project()
            .await
            .unwrap()
    );
    assert_eq!(
        tx.run_question_opt_ins(PROJECT).await.unwrap(),
        vec![(ALICE, EMAIL)]
    );
    tx.commit().await.unwrap();
}
