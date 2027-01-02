use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use yw_app::{AppError, DocumentRefused};

use crate::testing::{Bases, asked, model, path, paths};
use crate::{Found, KnowledgeError, MeaningUsed, SearchNotes, SearchNotesInput, Standing};

const BY_WORDS: Found = Found {
    by_name: false,
    by_words: true,
    by_meaning: false,
};

const BY_MEANING: Found = Found {
    by_name: false,
    by_words: false,
    by_meaning: true,
};

#[tokio::test]
async fn a_note_is_answered_once_by_its_best_section_and_names_the_others() {
    let mut bases = Bases::new().await;
    let text =
        "Above.\n\n# Fruit\n\n## Red\n\nAn apple, a ripe apple.\n\n## Green\n\nAnother apple.\n";
    bases.write(&bases.acme, "One.md", text).await;
    bases.index().await;
    let found = bases.find(&bases.acme, asked("ripe apple")).await;
    assert_eq!(found.hits.len(), 1);
    let hit = &found.hits[0];
    assert_eq!(hit.headings, ["Fruit", "Red"]);
    assert_eq!(hit.excerpt, "An apple, a ripe apple.");
    assert_eq!(hit.others, [["Fruit", "Green"]]);
}

#[tokio::test]
async fn a_question_in_another_language_finds_a_note_by_its_meaning() {
    let mut bases = Bases::new().await;
    bases.write(&bases.acme, "One.md", "An apple.").await;
    bases.write(&bases.acme, "Two.md", "A pear.").await;
    bases.index().await;
    let found = bases.find(&bases.acme, asked("яблуко")).await;
    assert_eq!(paths(&found), ["One.md"]);
    assert_eq!(found.hits[0].found, BY_MEANING);
    assert_eq!(found.coverage.meaning, MeaningUsed::Used);
}

#[tokio::test]
async fn without_the_model_words_find_and_the_answer_says_why() {
    let mut bases = Bases::new().await;
    bases.write(&bases.acme, "One.md", "An apple.").await;
    bases.read_all().await;
    for (standing, is_late, meaning) in [
        (Standing::Off, false, MeaningUsed::Off),
        (Standing::NotYet, false, MeaningUsed::Loading),
        (Standing::Failed, false, MeaningUsed::Failed),
        (Standing::On(model()), true, MeaningUsed::Late),
    ] {
        bases.meanings.put(standing);
        bases.meanings.is_late.store(is_late, Ordering::Relaxed);
        let found = bases.find(&bases.acme, asked("apple")).await;
        assert_eq!(paths(&found), ["One.md"], "{meaning:?}");
        assert_eq!(found.hits[0].found, BY_WORDS, "{meaning:?}");
        assert_eq!(found.coverage.meaning, meaning);
        assert_eq!(found.coverage.sections_without_meaning, 1, "{meaning:?}");
    }
}

#[tokio::test]
async fn the_notes_of_another_project_change_nothing() {
    let mut bases = Bases::new().await;
    bases.write(&bases.acme, "One.md", "An apple tree.").await;
    bases.write(&bases.acme, "Two.md", "An apple pie.").await;
    bases.index().await;
    let alone = bases.find(&bases.acme, asked("apple pie tree")).await;
    for number in 0..60 {
        let path = format!("Note {number}.md");
        // With the words of both counted together, the pie would be the rare one.
        bases.write(&bases.globex, &path, "An apple tree.").await;
    }
    bases.read_all().await;
    let beside = bases.find(&bases.acme, asked("apple pie tree")).await;
    assert_eq!(beside, alone);
}

#[tokio::test]
async fn a_name_as_it_is_written_comes_before_its_words() {
    let mut bases = Bases::new().await;
    let words = "The user name. Each user name is short.";
    bases.write(&bases.acme, "Words.md", words).await;
    let name = format!("{} Here stands user_name once.", "Filling. ".repeat(40));
    bases.write(&bases.acme, "Name.md", &name).await;
    bases.read_all().await;
    let found = bases.find(&bases.acme, asked("`user_name`")).await;
    assert_eq!(paths(&found), ["Name.md", "Words.md"]);
    let by_name: Vec<bool> = found.hits.iter().map(|hit| hit.found.by_name).collect();
    assert_eq!(by_name, [true, false]);

    let mut many = "# Short\n\nThe user name.\n\n".repeat(8);
    many.push_str(&format!("# Long\n\n{} user_name\n", "Filling. ".repeat(40)));
    bases.write(&bases.acme, "Many.md", &many).await;
    bases.read_all().await;
    let found = bases.find(&bases.acme, asked("user_name")).await;
    let many = found
        .hits
        .iter()
        .find(|hit| hit.document.path == path("Many.md"));
    assert_eq!(many.unwrap().headings, ["Long"]);
    assert!(many.unwrap().found.by_name);
}

#[tokio::test]
async fn what_was_done_once_and_what_was_decided_anew_come_later() {
    let mut bases = Bases::new().await;
    let settings =
        r#"{"knowledge": {"enabled": true, "roles": [{"folder": "Days", "role": "journal"}]}}"#;
    bases.set(&bases.acme, settings).await;
    let old = "---\nstatus: superseded by another one\n---\nAn apple.";
    bases.write(&bases.acme, "Old.md", old).await;
    bases.write(&bases.acme, "Days/Day.md", "An apple.").await;
    bases.write(&bases.acme, "Living.md", "An apple.").await;
    bases.read_all().await;
    let found = bases.find(&bases.acme, asked("apple")).await;
    assert_eq!(paths(&found), ["Living.md", "Days/Day.md", "Old.md"]);
    let is_superseded: Vec<bool> = found.hits.iter().map(|hit| hit.is_superseded).collect();
    assert_eq!(is_superseded, [false, false, true]);
}

#[tokio::test]
async fn a_folder_is_judged_by_where_a_note_lies_now() {
    let mut bases = Bases::new().await;
    let id = bases.write(&bases.acme, "Plans/One.md", "An apple.").await;
    bases
        .write(&bases.acme, "Plans of others/Two.md", "An apple.")
        .await;
    bases.index().await;
    let in_plans = || SearchNotesInput {
        folder: Some(path("plans")),
        ..asked("apple")
    };
    let found = bases.find(&bases.acme, in_plans()).await;
    assert_eq!(paths(&found), ["Plans/One.md"]);
    bases.put_at(&bases.acme, id, "One.md").await;
    let found = bases.find(&bases.acme, in_plans()).await;
    assert_eq!(paths(&found), Vec::<&str>::new());
}

#[tokio::test]
async fn the_next_best_note_takes_the_place_of_one_that_changed() {
    let mut bases = Bases::new().await;
    let best = bases.write(&bases.acme, "One.md", "Apple, apple.").await;
    bases
        .write(&bases.acme, "Two.md", "An apple among others.")
        .await;
    bases.read_all().await;
    bases.meanings.put(Standing::Off);
    let one = || SearchNotesInput {
        most: 1,
        ..asked("apple")
    };
    assert_eq!(paths(&bases.find(&bases.acme, one()).await), ["One.md"]);
    bases.overwrite(&bases.acme, best, "A pear.").await;
    assert_eq!(paths(&bases.find(&bases.acme, one()).await), ["Two.md"]);
}

#[tokio::test]
async fn an_importer_and_a_project_without_a_base_are_refused() {
    let bases = Bases::new().await;
    let search = SearchNotes::new(&bases.deps);
    let refused = search.execute(&bases.acme.robot, asked("apple")).await;
    assert!(matches!(
        refused,
        Err(KnowledgeError::App(AppError::Forbidden))
    ));
    bases.set(&bases.acme, "{}").await;
    let refused = search.execute(&bases.acme.alice, asked("apple")).await;
    let Err(KnowledgeError::App(AppError::Document(refused))) = refused else {
        panic!("not a refusal about documents: {refused:?}");
    };
    assert_eq!(*refused, DocumentRefused::Off);
}

#[tokio::test]
async fn a_note_with_every_name_is_found_behind_many_with_their_words() {
    let mut bases = Bases::new().await;
    for number in 0..12 {
        let at = format!("Words {number}.md");
        let text = "The user name. The other name.";
        bases.write(&bases.acme, &at, text).await;
    }
    let filling = "Filling. ".repeat(40);
    for (at, names) in [("One.md", "user_name"), ("Both.md", "user_name other_name")] {
        let text = format!("{filling} {names}");
        bases.write(&bases.acme, at, &text).await;
    }
    bases.read_all().await;
    let one = SearchNotesInput {
        most: 1,
        ..asked("user_name other_name")
    };
    let found = bases.find(&bases.acme, one).await;
    assert_eq!(paths(&found), ["Both.md"]);
}

#[tokio::test]
async fn a_name_in_very_many_sections_takes_no_longer_than_reading_them() {
    let mut bases = Bases::new().await;
    let text = "# a_b\n".repeat(100_000);
    bases.write(&bases.acme, "Many.md", &text).await;
    bases.read_all().await;
    let began = Instant::now();
    bases.find(&bases.acme, asked("a_b")).await;
    assert!(began.elapsed() < Duration::from_secs(20));
}
