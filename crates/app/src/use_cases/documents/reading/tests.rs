use std::collections::BTreeSet;

use yw_domain::document::{ConflictEnd, VersionCause};
use yw_domain::member::Role;

use super::super::testing::{Base, at, path, refusal};
use super::super::{DocumentChange, SettleConflictInput, SettleDocumentConflict};
use super::*;
use crate::use_cases::testing::document;
use crate::use_cases::{ApplySettings, RemoveMember};

fn reading(base: &Base) -> ReadDocuments {
    ReadDocuments::new(&base.env.deps)
}

#[tokio::test]
async fn a_list_read_in_portions_has_every_document_once_though_one_moves_meanwhile() {
    let base = Base::new().await;
    let mut ids = Vec::new();
    for name in ["a.md", "b.md", "Notes/c.md", "d.png", "e.md"] {
        ids.push(base.begin(name, "One\n").await);
    }
    let gone = base.begin("f.md", "One\n").await;
    base.remove(gone).await;
    let read = reading(&base);
    let all = DocumentFilter::default();

    let first = read.list(base.bob(), &all, None, 2).await.unwrap();
    base.put_at(base.alice(), ids[0], "z.md").await.unwrap();
    base.put_at(base.alice(), ids[4], "0.md").await.unwrap();
    let second = read.list(base.bob(), &all, first.next, 3).await.unwrap();

    assert_eq!((first.next, second.next), (Some(ids[1]), None));
    let listed = first.rows.iter().chain(&second.rows);
    let listed: Vec<_> = listed.map(|row| row.document.id).collect();
    assert_eq!(listed, ids);
    let removed = DocumentFilter {
        folder: None,
        removed: true,
    };
    let removed = read.list(base.bob(), &removed, None, 1).await.unwrap();
    assert_eq!(removed.rows[0].document.id, gone);
    assert_eq!(removed.next, None);
}

#[tokio::test]
async fn every_version_reads_as_it_was_written_by_whoever_wrote_it() {
    let base = Base::new().await;
    let carol = base.env.signed_in("carol", Role::Member).await;
    let id = base.begin("a.md", "One\n").await;
    base.overwrite(&carol, "a.md", id, "Two\n").await;
    base.put_at(base.bob(), id, "b.md").await.unwrap();
    let carol = Handle::parse("carol").unwrap();
    let remove = RemoveMember::new(&base.env.deps);
    remove.execute(base.alice(), &carol).await.unwrap();
    let read = reading(&base);

    // A path that it has left means it too.
    let first = read.history(base.bob(), &at("a.md"), None, 2).await;
    let first = first.unwrap();
    assert_eq!(first.document.path, path("b.md"));
    let now = at("b.md");
    let rest = read.history(base.bob(), &now, first.versions.next, 2).await;
    let rest = rest.unwrap();
    assert_eq!(rest.versions.next, None);
    let mut told = Vec::new();
    for row in first.versions.rows.iter().chain(&rest.versions.rows) {
        let [Signature::Member(author)] = &row.authors[..] else {
            panic!("one member: {row:?}");
        };
        let version = read.version(base.bob(), &now, Some(row.version.id)).await;
        let text = read.content(base.bob(), &version.unwrap()).await;
        let text = String::from_utf8(text.unwrap()).unwrap();
        told.push((author.as_str().to_owned(), row.version.cause.clone(), text));
    }
    let told: Vec<_> = told
        .iter()
        .map(|(author, cause, text)| (author.as_str(), cause, text.as_str()))
        .collect();
    assert_eq!(
        told,
        [
            ("bob", &VersionCause::Moved, "Two\n"),
            ("carol", &VersionCause::Written, "Two\n"),
            ("alice", &VersionCause::Written, "One\n"),
        ]
    );
}

#[tokio::test]
async fn a_removed_document_is_known_and_its_versions_read_but_it_says_nothing_now() {
    let base = Base::new().await;
    let id = base.begin("a.md", "One\n").await;
    let head = base.document(id).await.head;
    base.remove(id).await;
    let read = reading(&base);
    let facts = read.facts(base.bob(), &at("a.md"), None).await.unwrap();
    assert_eq!(facts.at.document.removed_at, Some(base.env.now()));
    assert_eq!(facts.at.shown.version.cause, VersionCause::Removed);
    let history = read.history(base.bob(), &at("a.md"), None, 9).await;
    assert_eq!(history.unwrap().versions.rows.len(), 2);

    let now = read.version(base.bob(), &at("a.md"), None).await;
    assert_eq!(refusal(now).code(), "document_removed");
    let now = read.paragraphs(base.bob(), &at("a.md"), 0).await;
    assert_eq!(refusal(now).code(), "document_removed");
    let then = read.version(base.bob(), &at("a.md"), Some(head)).await;
    let then = read.content(base.bob(), &then.unwrap()).await;
    assert_eq!(then.unwrap(), b"One\n");

    base.erase(id, head).await;
    let erased = DocumentRefused::TextErased { version: head };
    let then = read.version(base.bob(), &at("a.md"), Some(head)).await;
    assert_eq!(refusal(then), erased);
}

#[tokio::test]
async fn the_first_rule_that_fits_what_a_document_is_now_tells_its_role() {
    let base = Base::new().await;
    let rules = r#"{"knowledge": {"enabled": true, "roles": [
        {"folder": "Decisions", "role": "decision"},
        {"field": "type", "value": "journal", "role": "journal"}
    ]}}"#;
    let settings = ApplySettings::new(&base.env.deps);
    settings
        .execute(base.alice(), document(rules))
        .await
        .unwrap();
    let journal = "---\ntype: journal\n---\n";
    let mut ids = Vec::new();
    for (name, text, role) in [
        ("a.md", "type: journal\n", DocumentRole::Living),
        ("b.md", journal, DocumentRole::Journal),
        (
            "c.md",
            "---\ntype: [log, journal]\n---\n",
            DocumentRole::Journal,
        ),
        ("Decisions/d.md", journal, DocumentRole::Decision),
        ("e.txt", journal, DocumentRole::Living),
    ] {
        ids.push(base.begin(name, text).await);
        let facts = reading(&base).facts(base.bob(), &at(name), None).await;
        assert_eq!(facts.unwrap().role, role, "{name}");
    }
    let id = ids[0];
    let first = base.document(id).await.head;
    base.overwrite(base.bob(), "a.md", id, journal).await;
    let read = reading(&base);
    let facts = read.facts(base.bob(), &at("a.md"), Some(first)).await;
    assert_eq!(facts.unwrap().role, DocumentRole::Journal);
}

#[tokio::test]
async fn the_paragraphs_of_a_note_are_read_from_where_the_answer_before_ended() {
    let base = Base::new().await;
    let text: String = (0..PARAGRAPHS.paragraphs + 2)
        .map(|n| format!("Paragraph {n}\n\n"))
        .collect();
    base.begin("a.md", &text).await;
    base.begin("a.txt", &text).await;
    let read = reading(&base);

    let first = read.paragraphs(base.bob(), &at("a.md"), 0).await;
    let first = first.unwrap().shown;
    assert_eq!(first.left_out, 2);
    let skip = first.paragraphs.len();
    let rest = read.paragraphs(base.bob(), &at("a.md"), skip).await;
    let rest = rest.unwrap().shown;
    assert_eq!(rest.left_out, 0);
    let texts = first.paragraphs.iter().chain(&rest.paragraphs);
    let texts: BTreeSet<&str> = texts.map(|one| one.text.as_str()).collect();
    assert_eq!(texts.len(), PARAGRAPHS.paragraphs + 2);
    let beyond = read.paragraphs(base.bob(), &at("a.md"), 5_000).await;
    assert_eq!(beyond.unwrap().shown, ShownParagraphs::default());

    let file = read.paragraphs(base.bob(), &at("a.txt"), 0).await;
    assert_eq!(refusal(file).code(), "not_a_note");
}

/// What bob wrote from `from`, when alice had written something else since.
async fn stood_against(base: &Base, name: &str) -> DocumentChange {
    let id = base.begin(name, "One\n").await;
    let from = Some(base.document(id).await.head);
    base.overwrite(base.alice(), name, id, "Hers\n").await;
    base.write(base.bob(), name, from, "His\n").await.unwrap()
}

#[tokio::test]
async fn conflicts_with_long_texts_come_a_few_at_a_time_and_none_is_passed_over() {
    let base = Base::new().await;
    let long = |word: &str| format!("{}\n", word.repeat(900_000 / word.len()));
    let mut made = Vec::new();
    for name in ["a.md", "b.md"] {
        let id = base.begin(name, &long("one")).await;
        let from = Some(base.document(id).await.head);
        base.overwrite(base.alice(), name, id, &long("her")).await;
        let his = base.write(base.bob(), name, from, &long("his")).await;
        made.push(his.unwrap().conflicts.remove(0).id);
    }
    let read = reading(&base);
    let first = read.conflicts(base.bob(), None, false, None, 9).await;
    let first = first.unwrap();
    assert_eq!((first.rows.len(), first.next), (1, Some(made[0])));
    let rest = read.conflicts(base.bob(), None, false, first.next, 9).await;
    let rest = rest.unwrap();
    assert_eq!((rest.rows[0].conflict.id, rest.next), (made[1], None));
}

#[tokio::test]
async fn an_open_conflict_shows_both_sides_and_a_settled_one_who_settled_it() {
    let base = Base::new().await;
    let note = stood_against(&base, "a.md").await.conflicts.remove(0).id;
    let file = stood_against(&base, "a.png").await.conflicts.remove(0).id;
    let read = reading(&base);

    let first = read.conflicts(base.alice(), None, false, None, 1).await;
    let first = first.unwrap();
    assert_eq!(first.next, Some(note));
    let row = &first.rows[0];
    let bob = Handle::parse("bob").unwrap();
    assert_eq!(row.authors, [Signature::Member(bob)]);
    assert_eq!((&row.path, &row.settled_by), (&path("a.md"), &None));
    for (id, name) in [(note, "a.md"), (file, "a.png")] {
        let (of, edition) = read.other_edition(base.alice(), id).await.unwrap();
        assert_eq!((of, edition), (path(name), b"His\n".to_vec()));
    }

    let end = ConflictEnd::Dropped;
    let input = SettleConflictInput {
        conflict: note,
        end,
        run: None,
    };
    let settle = SettleDocumentConflict::new(&base.env.deps);
    settle.execute(base.alice(), input).await.unwrap();
    let of_note = at("a.md");
    let open = read.conflicts(base.bob(), Some(&of_note), false, None, 9);
    assert_eq!(open.await.unwrap().rows, []);
    let all = read.conflicts(base.bob(), Some(&of_note), true, None, 9);
    let all = all.await.unwrap();
    let alice = Handle::parse("alice").unwrap();
    assert_eq!(all.rows[0].settled_by, Some(alice));
    let gone = read.other_edition(base.bob(), note).await;
    assert_eq!(refusal(gone), DocumentRefused::ConflictSettled { end });
}
