//! A note changed, deleted and reacted to after it was written.

use yw_app::use_cases::{ChangeNoteInput, ReactToNoteInput};
use yw_domain::event::{AuthoredNote, NoteReacted};
use yw_domain::ids::NoteId;
use yw_domain::item::{Note, Reaction};

use super::*;

fn said(text: &str) -> NoteText {
    NoteText::parse(text).unwrap()
}

impl World {
    /// Alice writes "Off by a cent." on the item, under `key` when there is one.
    async fn noted(&self, item: ItemId, key: Option<&str>) -> NoteId {
        self.wrote(item, "Off by a cent.", key).await
    }

    /// Alice writes the text on the item, under `key` when there is one.
    async fn wrote(&self, item: ItemId, text: &str, key: Option<&str>) -> NoteId {
        let input = AddNoteInput {
            item,
            text: said(text),
            publish: false,
            source_key: key.map(|key| SourceKey::parse(key).unwrap()),
            files: NoteFiles::default(),
        };
        let made = self.app.add_note.execute(&self.alice, input).await;
        made.unwrap().note.id
    }

    /// `actor` changes the note to `text`.
    async fn change(
        &self,
        actor: &Actor,
        (item, note): (ItemId, NoteId),
        text: &str,
    ) -> Result<bool, AppError> {
        let input = ChangeNoteInput {
            item,
            note,
            text: said(text),
            only_from: None,
        };
        let changed = self.app.change_note.execute(actor, input).await?;
        Ok(changed.changed)
    }

    /// Bob gives the note "agree", or takes it back.
    async fn agree(&self, (item, note): (ItemId, NoteId), given: bool) -> Result<bool, AppError> {
        let input = ReactToNoteInput {
            item,
            note,
            reaction: Reaction::Agree,
            given,
        };
        self.app.react_to_note.execute(&self.bob, input).await
    }

    /// The notes of the item, newest first.
    async fn notes(&self, item: ItemId) -> Vec<Note> {
        let mut tx = self.store.begin().await.unwrap();
        let stored = tx.notes_of(self.project(), item).await.unwrap();
        stored.into_iter().map(|stored| stored.note).collect()
    }
}

#[tokio::test]
async fn an_author_changes_a_note_and_deletes_it_and_the_history_names_each_once() {
    let world = World::new().await;
    let item = world.item(1).await;
    let note = world.noted(item, None).await;
    let before = world.events().await.len();
    world.fakes.clock.advance(Duration::minutes(5));

    let on = (item, note);
    assert!(world.change(&world.alice, on, "Off by two.").await.unwrap());
    assert!(!world.change(&world.alice, on, "Off by two.").await.unwrap());

    let shown = &world.notes(item).await[0];
    assert_eq!(shown.text, said("Off by two."));
    assert_eq!(shown.edited_at, Some(world.fakes.clock.now()));

    let remove = || world.app.remove_note.execute(&world.alice, item, note);
    assert!(remove().await.unwrap());
    assert!(!remove().await.unwrap(), "it is gone");

    assert_eq!(world.notes(item).await, []);
    let authored = AuthoredNote {
        item,
        note,
        by: world.alice.member,
    };
    assert_eq!(
        world.kinds_after(before).await,
        [
            EventKind::NoteChanged(authored.clone()),
            EventKind::NoteRemoved(authored),
        ]
    );
}

#[tokio::test]
async fn a_refused_change_or_deletion_leaves_the_note_and_records_nothing() {
    let world = World::new().await;
    let (item, other) = (world.item(1).await, world.item(2).await);
    let by_hand = world.noted(item, None).await;
    let by_key = world.noted(item, Some("mail-1")).await;
    let asked = "Run r-00000000da7a asks:\n1. Which rate?\n\
                 Answer with: yw run answer r-00000000da7a \"<your answer>\"";
    let mut of_a_run = Vec::new();
    for text in [asked, "Answer to run r-00000000da7a:\nThe zero rate."] {
        of_a_run.push(world.wrote(item, text, None).await);
    }
    let before = (world.notes(item).await, world.events().await.len());

    let cases = [
        ("another member", &world.bob, item, by_hand, "forbidden"),
        ("a program's note", &world.alice, item, by_key, "note_stays"),
        (
            "a run's question without a key",
            &world.alice,
            item,
            of_a_run[0],
            "note_stays",
        ),
        (
            "the answer to it",
            &world.alice,
            item,
            of_a_run[1],
            "note_stays",
        ),
        ("another item", &world.alice, other, by_hand, "not_found"),
        ("an integration", &world.bot, item, by_hand, "forbidden"),
    ];
    for (case, actor, item, note, code) in cases {
        let changed = world.change(actor, (item, note), "Off by two.").await;
        assert_eq!(changed.unwrap_err().code(), code, "{case}");
        let removed = world.app.remove_note.execute(actor, item, note).await;
        assert_eq!(removed.unwrap_err().code(), code, "{case}");
    }
    let meanwhile = ChangeNoteInput {
        item,
        note: by_hand,
        text: said("Off by two."),
        only_from: Some(said("Off by three.")),
    };
    let refused = world.app.change_note.execute(&world.alice, meanwhile).await;
    assert_eq!(refused.unwrap_err().code(), "note_edited_meanwhile");

    assert_eq!(
        (world.notes(item).await, world.events().await.len()),
        before
    );
}

#[tokio::test]
async fn a_reaction_to_anyones_note_is_recorded_once_each_way_and_stays_out_of_the_history() {
    let world = World::new().await;
    let item = world.item(1).await;
    let note = world.noted(item, Some("mail-1")).await;
    let before = world.events().await.len();

    let reaction = ReactToNoteInput {
        item,
        note,
        reaction: Reaction::Agree,
        given: true,
    };
    let by_bot = world.app.react_to_note.execute(&world.bot, reaction).await;
    assert_eq!(by_bot.unwrap_err().code(), "forbidden");

    let on = (item, note);
    assert!(world.agree(on, true).await.unwrap());
    assert!(!world.agree(on, true).await.unwrap());
    assert!(world.agree(on, false).await.unwrap());
    assert!(!world.agree(on, false).await.unwrap());

    let reacted = |given| {
        EventKind::NoteReacted(NoteReacted {
            item,
            note,
            by: world.bob.member,
            reaction: Reaction::Agree,
            given,
        })
    };
    assert_eq!(
        world.kinds_after(before).await,
        [reacted(true), reacted(false)]
    );
    let mut tx = world.store.begin().await.unwrap();
    let history = tx.item_events(world.project(), item, None, 50).await;
    assert!(
        history
            .unwrap()
            .iter()
            .all(|event| event.kind.name() != "note_reacted")
    );
}
