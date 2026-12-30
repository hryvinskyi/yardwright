//! Delivery of active run questions and matching replies from a linked Telegram chat.

use std::sync::atomic::{AtomicU64, Ordering};

use async_trait::async_trait;
use yw_domain::ids::{HoldId, ItemId};
use yw_domain::item::{ChangeReason, NoteFiles, NoteText};
use yw_domain::notify::RETRY_AFTER;

use super::*;
use crate::ports::LinkUpdate;
use crate::records::BotMessage;
use crate::use_cases::testing::set_ends;
use crate::use_cases::{
    AddNote, AddNoteInput, HoldItem, HoldMade, LiftHold, LiftHoldInput, RunNote, RunNoteKind,
    RunQuestionHold, RunQuestions, TakeChannelLinks,
};

const CHAT: &str = "4242";
const EMAIL: &str = "alice@example.com";
const RUN: &str = "r-000000000001";
const FIRST_MESSAGE: u64 = 51;

/// A message of the project's bot.
fn sent(id: u64) -> BotMessage {
    BotMessage { bot: 900, id }
}

struct Telegram {
    sends: Arc<RecordingSender>,
    next_message: AtomicU64,
}

#[async_trait]
impl ChannelSender for Telegram {
    fn kind(&self) -> ChannelKind {
        ChannelKind::Telegram
    }

    async fn send(&self, to: &ChannelAddress, what: &Outgoing) -> Result<(), SendFailure> {
        self.sends.send(to, what).await
    }

    async fn send_question(
        &self,
        to: &ChannelAddress,
        what: &Outgoing,
    ) -> Result<Option<BotMessage>, SendFailure> {
        self.send(to, what).await?;
        Ok(Some(sent(
            self.next_message.fetch_add(1, Ordering::Relaxed),
        )))
    }
}

async fn setup() -> (World, Arc<RecordingSender>, RunQuestions) {
    let mut world = World::new().await;
    let email = Arc::new(RecordingSender::new(ChannelKind::Email));
    let telegram = Arc::new(Telegram {
        sends: world.telegram.clone(),
        next_message: AtomicU64::new(FIRST_MESSAGE),
    });
    let senders: [Arc<dyn ChannelSender>; 2] = [telegram, email.clone()];
    world.deps.channels = Arc::new(ChannelRegistry::new(senders));
    let who = world.env.alice.actor.member;
    world.confirmed(who, ChannelKind::Telegram, CHAT).await;
    let questions = RunQuestions::new(&world.deps);
    (world, email, questions)
}

async fn ask(world: &World, item: ItemId, turn: u32) -> HoldId {
    ask_with(world, item, turn, "").await
}

/// Asks a question with the lines of `choices` under it.
async fn ask_with(world: &World, item: ItemId, turn: u32, choices: &str) -> HoldId {
    let who = &world.env.alice.actor;
    let note = RunNote::parse(RUN, turn, RunNoteKind::Question).unwrap();
    let text = format!(
        "Run {RUN} asks:\n1. Which rate?\n{choices}\nAnswer with: yw run answer {RUN} \"<your answer>\"\n\nQuestion turn {turn}."
    );
    AddNote::new(&world.deps)
        .execute_run_turn(
            who,
            AddNoteInput {
                item,
                text: NoteText::parse(&text).unwrap(),
                publish: false,
                source_key: None,
                files: NoteFiles::default(),
            },
            &note,
        )
        .await
        .unwrap();
    let question = RunQuestionHold::parse(RUN, turn).unwrap();
    let HoldMade::Held { hold, .. } = HoldItem::new(&world.deps)
        .run_question(who, item, &question)
        .await
        .unwrap()
    else {
        panic!("a hold for the question");
    };
    hold.id
}

#[tokio::test]
async fn question_delivery_requires_opt_in_and_sends_one_link_to_each_confirmed_destination() {
    let (world, email, questions) = setup().await;
    let who = &world.env.alice.actor;
    assert!(matches!(
        questions
            .set_preference(who, ChannelKind::Email, true)
            .await,
        Err(crate::AppError::ChannelUnavailable)
    ));
    world.confirmed(who.member, ChannelKind::Email, EMAIL).await;
    let item = world.env.item("gh:acme/widgets#51").await;
    ask(&world, item, 1).await;

    assert_eq!(questions.send_pending().await.unwrap(), 0);
    assert!(world.telegram.calls().is_empty() && email.calls().is_empty());
    let choices = questions.preferences(who).await.unwrap();
    assert_eq!(choices.len(), 2);
    assert!(
        choices
            .iter()
            .all(|choice| choice.confirmed && !choice.enabled)
    );
    for kind in [ChannelKind::Telegram, ChannelKind::Email] {
        questions.set_preference(who, kind, true).await.unwrap();
    }

    assert_eq!(questions.send_pending().await.unwrap(), 2);
    assert_eq!(questions.send_pending().await.unwrap(), 0);
    for (sender, address) in [(&world.telegram, CHAT), (&email, EMAIL)] {
        let calls = sender.calls();
        let [call] = calls.as_slice() else {
            panic!("expected one successful question delivery, got {calls:?}");
        };
        assert_eq!(call.to.as_str(), address);
        let Outgoing::Notice { text, base } = &call.what else {
            panic!("expected question notice");
        };
        assert_eq!(text.lines.len(), 1);
        assert_eq!(
            base.join(&text.lines[0].path),
            format!("{BASE}/ui/questions#turn-{item}-{RUN}-1")
        );
    }

    for kind in [ChannelKind::Telegram, ChannelKind::Email] {
        questions.set_preference(who, kind, false).await.unwrap();
    }
    ask(&world, world.env.item("gh:acme/widgets#52").await, 1).await;
    assert_eq!(questions.send_pending().await.unwrap(), 0);
    assert_eq!((world.telegram.calls().len(), email.calls().len()), (1, 1));
}

#[tokio::test]
async fn a_question_waits_while_its_project_is_to_be_deleted() {
    let (world, _, questions) = setup().await;
    let who = &world.env.alice.actor;
    let telegram = ChannelKind::Telegram;
    questions.set_preference(who, telegram, true).await.unwrap();
    ask(&world, world.env.item("gh:acme/widgets#54").await, 1).await;
    world.env.ends(None).await;
    assert_eq!(questions.send_pending().await.unwrap(), 0);
    let refused = questions.set_preference(who, telegram, true).await;
    assert_eq!(refused.unwrap_err().code(), "project_ends");
    set_ends(&*world.deps.store, world.env.project, None).await;
    assert_eq!(questions.send_pending().await.unwrap(), 1);
}

#[tokio::test]
async fn telegram_replies_answer_only_the_current_question_in_the_confirmed_chat() {
    let (world, _, questions) = setup().await;
    let who = &world.env.alice.actor;
    questions
        .set_preference(who, ChannelKind::Telegram, true)
        .await
        .unwrap();
    let item = world.env.item("gh:acme/widgets#53").await;
    let first_hold = ask(&world, item, 1).await;
    assert_eq!(questions.send_pending().await.unwrap(), 1);

    let reply = |chat, id, text: &str, sent_at| LinkUpdate {
        chat: ChannelAddress::parse(ChannelKind::Telegram, chat).unwrap(),
        private: true,
        reply_to: Some(sent(id)),
        text: text.to_owned(),
        sent_at,
    };
    let deliver = |updates| {
        world.inbox.deliver(Ok(updates));
        TakeChannelLinks::new(&world.deps)
    };
    let now = world.now();
    deliver(vec![
        reply("5151", FIRST_MESSAGE, "Someone else's chat", now),
        reply(CHAT, FIRST_MESSAGE + 99, "Another message", now),
        reply(
            CHAT,
            FIRST_MESSAGE,
            "Before this chat was confirmed",
            now - Duration::seconds(1),
        ),
    ])
    .execute()
    .await
    .unwrap();
    assert!(questions.list(who).await.unwrap()[0].answer.is_none());
    let not_saved = "Not saved: this message has no question that is still open. Open Questions in yw to see yours.";
    let told = || {
        let mut plain = Vec::new();
        for call in world.telegram.taken() {
            if let Outgoing::Plain(text) = call.what {
                plain.push((call.to.as_str().to_owned(), text));
            }
        }
        plain
    };
    let in_chat = |texts: &[&str]| -> Vec<(String, String)> {
        texts
            .iter()
            .map(|text| (CHAT.to_owned(), (*text).to_owned()))
            .collect()
    };
    assert_eq!(told(), in_chat(&[not_saved]), "a stranger learns nothing");

    deliver(vec![
        reply(CHAT, FIRST_MESSAGE, "Zero.", now),
        reply(CHAT, FIRST_MESSAGE, "Zero.", now),
        reply(CHAT, FIRST_MESSAGE, "Replace the saved answer.", now),
    ])
    .execute()
    .await
    .unwrap();
    assert_eq!(
        questions.list(who).await.unwrap()[0].answer.as_deref(),
        Some("Zero.")
    );
    let saved = "Answer saved in yw.";
    let first_stands = "Not saved: this question already has an answer, and the first one stands.";
    assert_eq!(told(), in_chat(&[not_saved, saved, saved, first_stands]));

    LiftHold::new(&world.deps)
        .execute(
            who,
            LiftHoldInput {
                item,
                hold: first_hold,
                reason: ChangeReason::parse("The run continued.").unwrap(),
            },
        )
        .await
        .unwrap();
    ask(&world, item, 2).await;
    assert_eq!(questions.send_pending().await.unwrap(), 1);
    deliver(vec![reply(CHAT, FIRST_MESSAGE, "Old turn.", now)])
        .execute()
        .await
        .unwrap();
    assert!(questions.list(who).await.unwrap()[0].answer.is_none());
    assert_eq!(told().last(), in_chat(&[not_saved]).first());

    questions
        .set_preference(who, ChannelKind::Telegram, false)
        .await
        .unwrap();
    deliver(vec![reply(
        CHAT,
        FIRST_MESSAGE + 1,
        "After opting out.",
        now,
    )])
    .execute()
    .await
    .unwrap();
    assert!(questions.list(who).await.unwrap()[0].answer.is_none());
}

#[tokio::test]
async fn a_failed_question_send_retries_once_due_and_is_kept_as_delivered() {
    let (world, _, questions) = setup().await;
    let who = &world.env.alice.actor;
    questions
        .set_preference(who, ChannelKind::Telegram, true)
        .await
        .unwrap();
    ask(&world, world.env.item("gh:acme/widgets#54").await, 1).await;
    world.telegram.answer([Err(SendFailure {
        kind: SendFailureKind::Transient,
        reason: FailureReason::Timeout,
    })]);

    assert_eq!(questions.send_pending().await.unwrap(), 0);
    assert_eq!(world.telegram.calls().len(), 1);
    world.advance(RETRY_AFTER[0] - Duration::seconds(1));
    assert_eq!(questions.send_pending().await.unwrap(), 0);
    assert_eq!(world.telegram.calls().len(), 1);
    world.advance(Duration::seconds(1));
    assert_eq!(questions.send_pending().await.unwrap(), 1);
    assert_eq!(questions.send_pending().await.unwrap(), 0);
    assert_eq!(world.telegram.calls().len(), 2);
    assert_eq!(world.telegram.taken().len(), 1);
}

#[tokio::test]
async fn gone_chat_disables_question_alerts_until_reconfirmed() {
    let (world, _, questions) = setup().await;
    let who = &world.env.alice.actor;
    questions
        .set_preference(who, ChannelKind::Telegram, true)
        .await
        .unwrap();
    ask(&world, world.env.item("gh:acme/widgets#55").await, 1).await;
    world.telegram.answer([Err(SendFailure {
        kind: SendFailureKind::AddressGone,
        reason: FailureReason::UnknownAddress,
    })]);
    assert_eq!(questions.send_pending().await.unwrap(), 0);
    let channels = questions.preferences(who).await.unwrap();
    let chat = channels
        .iter()
        .find(|c| c.kind == ChannelKind::Telegram)
        .unwrap();
    assert!(!chat.confirmed && !chat.enabled);
    assert_eq!(questions.send_pending().await.unwrap(), 0);
    assert_eq!(world.telegram.calls().len(), 1);
}

#[tokio::test]
async fn a_question_reply_is_read_again_after_the_store_fails_to_save_it() {
    let (world, _, questions) = setup().await;
    let who = &world.env.alice.actor;
    questions
        .set_preference(who, ChannelKind::Telegram, true)
        .await
        .unwrap();
    ask(&world, world.env.item("gh:acme/widgets#55").await, 1).await;
    assert_eq!(questions.send_pending().await.unwrap(), 1);
    world.inbox.deliver(Ok(vec![LinkUpdate {
        chat: ChannelAddress::parse(ChannelKind::Telegram, CHAT).unwrap(),
        private: true,
        reply_to: Some(sent(FIRST_MESSAGE)),
        text: "Zero.".to_owned(),
        sent_at: world.now(),
    }]));
    world.env.fakes.store.fail_next_commit();
    let inbox = TakeChannelLinks::new(&world.deps);

    let failed = inbox.execute().await.unwrap();
    assert_eq!(failed.failed, 1);
    assert!(questions.list(who).await.unwrap()[0].answer.is_none());
    assert!(
        world
            .telegram
            .calls()
            .iter()
            .all(|call| matches!(call.what, Outgoing::Notice { .. }))
    );

    let retried = inbox.execute().await.unwrap();
    assert_eq!(retried.read, 1);
    assert_eq!(retried.failed, 0);
    assert_eq!(
        questions.list(who).await.unwrap()[0].answer.as_deref(),
        Some("Zero.")
    );
    assert_eq!(inbox.execute().await.unwrap().read, 0);
}

#[tokio::test]
async fn an_answer_behind_a_full_batch_is_saved_in_the_same_pass() {
    let (world, _, questions) = setup().await;
    let who = &world.env.alice.actor;
    questions
        .set_preference(who, ChannelKind::Telegram, true)
        .await
        .unwrap();
    ask(&world, world.env.item("gh:acme/widgets#57").await, 1).await;
    assert_eq!(questions.send_pending().await.unwrap(), 1);
    let answer = LinkUpdate {
        chat: ChannelAddress::parse(ChannelKind::Telegram, CHAT).unwrap(),
        private: true,
        reply_to: Some(sent(FIRST_MESSAGE)),
        text: "Zero.".to_owned(),
        sent_at: world.now(),
    };
    let chatter = LinkUpdate {
        reply_to: None,
        text: "hello".to_owned(),
        ..answer.clone()
    };
    world.inbox.deliver(Ok(vec![chatter; 3]));
    world.inbox.deliver(Ok(vec![answer]));

    let pass = TakeChannelLinks::new(&world.deps).execute().await.unwrap();
    assert_eq!(pass.read, 4);
    assert_eq!(
        questions.list(who).await.unwrap()[0].answer.as_deref(),
        Some("Zero.")
    );
}

#[tokio::test]
async fn a_reply_that_cannot_be_an_answer_does_not_block_the_next_update() {
    for choices in ["", "   a) None\n"] {
        let (world, _, questions) = setup().await;
        let who = &world.env.alice.actor;
        questions
            .set_preference(who, ChannelKind::Telegram, true)
            .await
            .unwrap();
        let item = world.env.item("gh:acme/widgets#56").await;
        ask_with(&world, item, 1, choices).await;
        assert_eq!(questions.send_pending().await.unwrap(), 1);
        let valid = LinkUpdate {
            chat: ChannelAddress::parse(ChannelKind::Telegram, CHAT).unwrap(),
            private: true,
            reply_to: Some(sent(FIRST_MESSAGE)),
            text: "Zero.".to_owned(),
            sent_at: world.now(),
        };
        world.inbox.deliver(Ok(vec![
            LinkUpdate {
                text: " ".to_owned(),
                ..valid.clone()
            },
            valid,
        ]));
        let inbox = TakeChannelLinks::new(&world.deps);

        let processed = inbox.execute().await.unwrap();
        assert_eq!(processed.read, 2);
        let told = world
            .telegram
            .taken()
            .into_iter()
            .filter_map(|call| match call.what {
                Outgoing::Plain(text) => Some(text),
                Outgoing::Notice { .. } => None,
            });
        assert_eq!(
            told.collect::<Vec<_>>(),
            [
                "Not saved: the answer is empty or too long. Reply to the question again with a shorter one.",
                "Answer saved in yw."
            ]
        );
        assert_eq!(
            questions.list(who).await.unwrap()[0].answer.as_deref(),
            Some("Zero.")
        );
        assert_eq!(inbox.execute().await.unwrap().read, 0);
    }
}
