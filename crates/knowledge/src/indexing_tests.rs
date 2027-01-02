use time::Duration;

use yw_domain::document::DocumentRole;
use yw_domain::ids::ProjectId;

use crate::testing::{Bases, ON, asked, paths};
use crate::{MeaningUsed, SearchNotesInput, Standing};

#[tokio::test]
async fn a_change_is_never_answered_as_it_was_and_is_found_after_the_next_pass() {
    let mut bases = Bases::new().await;
    let id = bases.write(&bases.acme, "One.md", "An apple.").await;
    assert_eq!(bases.index().await, 1);
    let found = bases.find(&bases.acme, asked("apple")).await;
    assert_eq!(found.hits[0].excerpt, "An apple.");

    bases.overwrite(&bases.acme, id, "A pear.").await;
    let behind = bases.find(&bases.acme, asked("apple")).await;
    assert_eq!((paths(&behind), behind.coverage.notes_to_come), (vec![], 1));
    assert_eq!(bases.index().await, 1);
    let found = bases.find(&bases.acme, asked("pear")).await;
    assert_eq!(found.hits[0].excerpt, "A pear.");
    assert_eq!(found.coverage.notes_to_come, 0);

    bases.put_at(&bases.acme, id, "Elsewhere/Two.md").await;
    let moved = bases.find(&bases.acme, asked("pear")).await;
    assert_eq!(paths(&moved), ["Elsewhere/Two.md"]);
    bases.index().await;
    let found = bases.find(&bases.acme, asked("two")).await;
    assert_eq!(paths(&found), ["Elsewhere/Two.md"]);

    bases.remove(&bases.acme, id).await;
    let removed = bases.find(&bases.acme, asked("pear")).await;
    assert_eq!(paths(&removed), Vec::<&str>::new());
    bases.index().await;
    let gone = bases.find(&bases.acme, asked("pear")).await;
    assert_eq!(gone.coverage.sections, 0);
}

#[tokio::test]
async fn a_service_that_begins_finds_what_changed_while_it_was_away() {
    let mut bases = Bases::new().await;
    let changed = bases.write(&bases.acme, "Changed.md", "An apple.").await;
    let removed = bases.write(&bases.acme, "Removed.md", "An apple.").await;
    bases.write(&bases.acme, "Same.md", "An apple.").await;
    bases.index().await;
    bases.meanings.portions();

    bases.overwrite(&bases.acme, changed, "A pear.").await;
    bases.remove(&bases.acme, removed).await;
    bases.restart();
    let behind = bases.find(&bases.acme, asked("apple")).await;
    assert_eq!(behind.coverage.notes_to_come, 2);
    assert_eq!(bases.index().await, 1);
    assert_eq!(bases.meanings.portions(), [1]);
    let found = bases.find(&bases.acme, asked("apple")).await;
    assert_eq!(paths(&found), ["Same.md"]);
    assert_eq!(found.coverage.sections, 2);
    assert_eq!(found.coverage.notes_to_come, 0);
}

#[tokio::test]
async fn many_notes_are_looked_through_in_portions_and_none_is_left_out() {
    let mut bases = Bases::new().await;
    let first_note = bases.write(&bases.acme, "First.md", "An apple.").await;
    for number in 1..120 {
        let path = format!("Note {number}.md");
        bases.write(&bases.acme, &path, "An apple.").await;
    }
    bases.indexing.look().await.unwrap();
    let first = bases.indexing.read_next().await.unwrap();
    assert_eq!(first.notes.unwrap(), 50);
    let some = bases.find(&bases.acme, asked("apple")).await;
    assert_eq!(some.coverage.notes_to_come, 70);
    bases.overwrite(&bases.acme, first_note, "A plum.").await;
    let some = bases.find(&bases.acme, asked("plum")).await;
    assert_eq!(some.coverage.notes_to_come, 71);
    bases.remove(&bases.acme, first_note).await;
    let some = bases.find(&bases.acme, asked("plum")).await;
    assert_eq!(some.coverage.notes_to_come, 70);
    // Behind what was looked through already.
    bases.write(&bases.acme, "Late.md", "A pear.").await;
    bases.read_all().await;
    let all = bases.find(&bases.acme, asked("pear")).await;
    assert_eq!(all.coverage.sections, 120);
    assert_eq!(all.coverage.notes_to_come, 0);
    assert_eq!(paths(&all), ["Late.md"]);
}

#[tokio::test]
async fn what_the_project_says_of_its_documents_reaches_notes_that_nobody_changed() {
    let mut bases = Bases::new().await;
    bases.write(&bases.acme, "Plans/One.md", "An apple.").await;
    bases.index().await;
    bases.meanings.portions();
    let decisions = || SearchNotesInput {
        role: Some(DocumentRole::Decision),
        ..asked("apple")
    };
    let none = bases.find(&bases.acme, decisions()).await;
    assert_eq!(paths(&none), Vec::<&str>::new());

    let roles =
        r#"{"knowledge": {"enabled": true, "roles": [{"folder": "Plans", "role": "decision"}]}}"#;
    bases.set(&bases.acme, roles).await;
    let behind = bases.find(&bases.acme, decisions()).await;
    assert_eq!(behind.coverage.notes_to_come, 1);
    assert_eq!(bases.index().await, 1);
    let one = bases.find(&bases.acme, decisions()).await;
    assert_eq!(paths(&one), ["Plans/One.md"]);
    assert_eq!(one.hits[0].role, DocumentRole::Decision);
    assert_eq!(bases.meanings.portions(), Vec::<usize>::new());
}

#[tokio::test]
async fn a_base_that_is_switched_off_keeps_its_vectors_and_gets_no_new_ones() {
    let mut bases = Bases::new().await;
    bases.write(&bases.acme, "One.md", "An apple.").await;
    bases.index().await;
    let id = bases.write(&bases.acme, "Two.md", "A pear.").await;
    bases.read_all().await;
    bases.meanings.portions();

    bases.set(&bases.acme, "{}").await;
    bases.index().await;
    assert_eq!(bases.meanings.portions(), Vec::<usize>::new());

    bases.set(&bases.acme, ON).await;
    bases.overwrite(&bases.acme, id, "Another pear.").await;
    assert_eq!(bases.index().await, 1);
    assert_eq!(bases.meanings.portions(), [1]);
}

#[tokio::test]
async fn nothing_stays_of_a_project_that_was_erased() {
    let mut bases = Bases::new().await;
    bases.write(&bases.acme, "One.md", "An apple.").await;
    bases.index().await;
    let erased = ProjectId(9000);
    let index = bases.deps.index.clone();
    let of_acme = index.documents(&bases.acme.alice.project.to_string());
    let of_acme = of_acme.unwrap();
    let nothing = std::collections::BTreeSet::new();
    index
        .put(&erased.to_string(), &of_acme[0], &[], &nothing)
        .unwrap();
    bases.indexing.look().await.unwrap();
    assert_eq!(
        index.shelves().unwrap(),
        [bases.acme.alice.project.to_string()]
    );
}

#[tokio::test]
async fn the_model_is_loaded_once_there_is_a_note_in_a_base() {
    let mut bases = Bases::new().await;
    bases.meanings.put(Standing::NotYet);
    bases.index().await;
    assert_eq!(
        crate::Meanings::standing(&*bases.meanings),
        Standing::NotYet
    );
    let nothing = bases.find(&bases.acme, asked("apple")).await;
    assert_eq!(nothing.coverage.meaning, MeaningUsed::Used);
    bases.write(&bases.acme, "One.md", "An apple.").await;
    bases.index().await;
    assert_eq!(
        crate::Meanings::standing(&*bases.meanings),
        Standing::On(crate::testing::model())
    );
}

#[tokio::test]
async fn a_quick_model_gets_more_and_more_openings_and_one_that_became_slow_fewer() {
    let mut bases = Bases::new().await;
    for number in 0..16 {
        let path = format!("Note {number}.md");
        bases.write(&bases.acme, &path, "An apple.").await;
    }
    bases.index().await;
    assert_eq!(bases.meanings.portions(), [1, 2, 4, 8, 1]);

    bases.fakes.clock.run_by(Duration::seconds(2));
    for number in 0..64 {
        let path = format!("Later {number}.md");
        bases.write(&bases.acme, &path, "An apple.").await;
    }
    bases.index().await;
    assert_eq!(bases.meanings.portions(), [32, 16, 8, 4, 2, 1, 1]);
}

#[tokio::test]
async fn words_that_are_gone_leave_the_file_within_an_hour() {
    let mut bases = Bases::new().await;
    let id = bases.write(&bases.acme, "One.md", "A zanzibarian.").await;
    bases.index().await;
    bases.indexing.purge_when_due().await.unwrap();
    bases.overwrite(&bases.acme, id, "A pear.").await;
    bases.index().await;
    bases.indexing.purge_when_due().await.unwrap();
    assert!(bases.file_holds("zanzibarian"));
    bases.fakes.clock.advance(Duration::hours(1));
    bases.indexing.purge_when_due().await.unwrap();
    assert!(!bases.file_holds("zanzibarian"));
}
