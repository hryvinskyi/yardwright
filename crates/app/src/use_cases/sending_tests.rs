//! What a member sends under a key of the sending: made once, and in everything else as if it had
//! been sent without a key.

use yw_domain::ids::ItemId;
use yw_domain::item::{HoldText, NoteFiles, NoteText, SendingKey, Title};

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
