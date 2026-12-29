//! What a member sends under a key of the sending: made once, and in everything else as if it had
//! been sent without a key.

use yw_domain::handle::Handle;
use yw_domain::ids::ItemId;
use yw_domain::item::{HoldText, NoteFiles, NoteText, SendingKey, Title};
use yw_domain::message::{Body, Importance, SessionLabel, Subject};

use super::testing::Env;
use super::*;
use crate::error::AppError;
use crate::records::SourceKey;

fn key(text: &str) -> SendingKey {
    SendingKey::parse(text).unwrap()
}

fn says(item: ItemId, text: &str) -> AddNoteInput {
    AddNoteInput {
        item,
        text: NoteText::parse(text).unwrap(),
        publish: false,
        source_key: None,
        files: NoteFiles::default(),
    }
}

#[tokio::test]
async fn a_comment_sent_again_under_its_key_is_the_one_already_written() {
    let env = Env::new().await;
    let app = UseCases::new(&env.deps);
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let item = env.item("gh:acme/widgets#42").await;
    let other = env.item("gh:acme/widgets#43").await;
    let sent = key("a-1");
    let send = |who, item, key| {
        app.add_note
            .execute_sent(who, says(item, "It rounds."), key)
    };
    let made = send(bob, item, &sent).await.unwrap();
    assert!(!made.existing);
    let edit = ChangeNoteInput {
        item,
        note: made.note.id,
        text: NoteText::parse("It rounds down.").unwrap(),
        only_from: None,
    };
    let edited = app.change_note.execute(bob, edit).await.unwrap();
    assert!(edited.changed, "it is its author's to change");
    let before = env.events().await.len();

    let again = send(bob, item, &sent).await.unwrap();
    assert_eq!((again.note, again.existing), (edited.note, true));
    assert_eq!(env.kinds_after(before).await, []);
    for (case, who, item, key) in [
        ("another member's sending", alice, item, &sent),
        ("one to another item", bob, other, &sent),
        ("another sending", bob, item, &key("a-2")),
    ] {
        assert!(!send(who, item, key).await.unwrap().existing, "{case}");
    }
    let asked = ItemContextInput {
        item,
        notes_budget: 0,
    };
    let read = app.item_context.execute(bob, asked).await.unwrap();
    assert!(read.following, "whoever comments on an item follows it");
}

#[tokio::test]
async fn a_conversation_started_again_under_its_key_is_the_one_already_started() {
    let env = Env::new().await;
    let app = UseCases::new(&env.deps);
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let asks = |handle: &str| StartThreadInput {
        subject: Subject::parse("Refunds").unwrap(),
        to: Addressees::Members(vec![Handle::parse(handle).unwrap()]),
        item: None,
        label: SessionLabel::parse("web").unwrap(),
        body: Body::parse("Half up?").unwrap(),
        importance: Importance::High,
        ack_required: false,
    };
    let sent = key("a-1");
    let start = &app.start_thread;
    let first = start.execute_sent(bob, asks("alice"), &sent).await.unwrap();
    assert!(!first.existing);
    let thread = first.thread.record.id;
    let reply = PostMessageInput {
        thread,
        label: SessionLabel::parse("web").unwrap(),
        body: Body::parse("Half even.").unwrap(),
        importance: Importance::Normal,
        ack_required: false,
    };
    app.post_message.execute(alice, reply).await.unwrap();
    let before = env.events().await.len();

    let again = start
        .execute_sent(bob, asks("nobody"), &sent)
        .await
        .unwrap();
    assert_eq!(
        (again.thread, again.message, again.existing),
        (first.thread, first.message, true),
        "whatever else it says, and with the message it was started with"
    );
    assert_eq!(env.kinds_after(before).await, []);
    for (case, who, to, key) in [
        ("another member's sending", alice, "bob", &sent),
        ("another sending", bob, "alice", &key("a-2")),
    ] {
        let other = start.execute_sent(who, asks(to), key).await.unwrap();
        assert!(!other.existing, "{case}");
    }
}

#[tokio::test]
async fn a_message_sent_again_under_its_key_is_the_one_already_posted() {
    let env = Env::new().await;
    let app = UseCases::new(&env.deps);
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let label = || SessionLabel::parse("web").unwrap();
    let asks = || StartThreadInput {
        subject: Subject::parse("Refunds").unwrap(),
        to: Addressees::Members(vec![Handle::parse("alice").unwrap()]),
        item: None,
        label: label(),
        body: Body::parse("Half up?").unwrap(),
        importance: Importance::Normal,
        ack_required: false,
    };
    let thread = app.start_thread.execute(bob, asks()).await.unwrap();
    let elsewhere = app.start_thread.execute(bob, asks()).await.unwrap();
    let says = |thread, body: &str| PostMessageInput {
        thread,
        label: label(),
        body: Body::parse(body).unwrap(),
        importance: Importance::High,
        ack_required: false,
    };
    let (thread, elsewhere) = (thread.thread.record.id, elsewhere.thread.record.id);
    let sent = key("a-1");
    let post = &app.post_message;
    let first = says(thread, "Half even.");
    let first = post.execute_sent(alice, first, &sent).await.unwrap();
    assert!(!first.existing);
    let before = env.events().await.len();

    let again = says(thread, "Something else.");
    let again = post.execute_sent(alice, again, &sent).await.unwrap();
    assert_eq!((again.message, again.existing), (first.message, true));
    assert_eq!(env.kinds_after(before).await, []);
    for (case, who, thread, key) in [
        ("another member's sending", bob, thread, &sent),
        ("another conversation", alice, elsewhere, &sent),
        ("another sending", alice, thread, &key("a-2")),
    ] {
        let other = says(thread, "Half even.");
        let other = post.execute_sent(who, other, key).await.unwrap();
        assert!(!other.existing, "{case}");
    }
}

#[tokio::test]
async fn no_script_gives_a_key_that_stands_for_a_members_sending() {
    let env = Env::new().await;
    let app = UseCases::new(&env.deps);
    let alice = &env.alice.actor;
    let item = env.item("gh:acme/widgets#42").await;
    let before = env.events().await.len();
    let sent = SourceKey::of_sending(env.bob.actor.member, item, &key("a-1"));

    let note = AddNoteInput {
        source_key: Some(sent.clone()),
        ..says(item, "It rounds.")
    };
    let hold = HoldItemInput {
        item,
        wait: HoldAsk::NeedsPerson,
        text: HoldText::parse("Finance decides the rule").unwrap(),
        source_key: Some(sent.clone()),
    };
    let mut new = CreateItemInput::new(None, Title::parse("Late fees").unwrap());
    new.import_key = Some(sent);
    let refused = [
        app.add_note.execute(alice, note).await.map(drop),
        app.hold_item.execute(alice, hold).await.map(drop),
        app.create_item.execute(alice, new).await.map(drop),
    ];
    for answer in refused {
        assert!(matches!(answer, Err(AppError::Forbidden)), "{answer:?}");
    }
    assert_eq!(env.kinds_after(before).await, []);
}
