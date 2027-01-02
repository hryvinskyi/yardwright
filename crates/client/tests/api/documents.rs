//! The documents of a project: what the client sends is what the server reads, and every answer is understood.

use std::collections::BTreeSet;

use serde_json::json;

use yw_client::api::{
    ChangeOutcome, DocumentName, DocumentsQuery, EditNote, EraseVersions, KnownVersion,
    MoveDocument, NamedParagraph, NoteEdit, NotesSearch, OrNewer, RemoveDocument, RestoreDocument,
    SettleConflict, WriteDocument, WrittenBy,
};
use yw_client::{Client, ClientError, ClientOptions, server_url::ServerUrl, token::Token};
use yw_domain::document::{ConflictEnd, DocumentPath, DocumentRole, Editions, VersionCause};
use yw_domain::ids::VersionId;
use yw_domain::item::SendingKey;
use yw_test_server::TestServer;

use crate::support::{World, client, run};

fn path(text: &str) -> DocumentPath {
    DocumentPath::parse(text).unwrap()
}

fn named(text: &str) -> DocumentName {
    DocumentName::Path(path(text))
}

fn key(text: &str) -> SendingKey {
    SendingKey::parse(text).unwrap()
}

fn writing(text: &str, from: Option<VersionId>, sent: &str) -> WriteDocument {
    WriteDocument {
        document: named(text),
        key: key(sent),
        from,
        accept_loss: false,
        run: None,
    }
}

fn world() -> World {
    let world = World::new();
    let settings = json!({"knowledge": {"enabled": true}});
    world.server.settings(&world.alice, settings).unwrap();
    world
}

#[test]
fn a_document_goes_through_all_that_a_member_can_do_with_it() {
    let world = world();
    let (alice, bob) = (world.client(&world.alice), world.client(&world.bob));
    run(async {
        let new = writing("Notes/The plan & more.md", None, "new");
        let made = bob.write_document(&new, b"One\n\nTwo\n".to_vec()).await;
        let made = made.unwrap();
        let first = made.version;

        let found = bob.document_paragraphs(&new.document, 1).await.unwrap();
        let edit = EditNote {
            document: new.document.clone(),
            key: key("edit"),
            edits: vec![
                NoteEdit::Replace {
                    paragraph: NamedParagraph {
                        fingerprint: found.paragraphs[0].fingerprint.clone(),
                        headings: Some(Vec::new()),
                        nth: Some(0),
                    },
                    text: "Two, edited".to_owned(),
                },
                NoteEdit::Under {
                    headings: Vec::new(),
                    text: "Three".to_owned(),
                },
            ],
            run: None,
        };
        let edited = alice.edit_document(&edit).await.unwrap();

        let to = MoveDocument {
            document: DocumentName::Id(made.document.id),
            to: path("Ideas.md"),
            from: edited.version,
            run: None,
        };
        let moved = bob.move_document(&to).await.unwrap();
        assert!(moved.left_name.is_some());
        let gone = RemoveDocument {
            document: named("Ideas.md"),
            from: moved.version,
            run: None,
        };
        let gone = bob.remove_document(&gone).await.unwrap();
        assert!(gone.document.removed_at.is_some());
        let query = DocumentsQuery {
            folder: None,
            removed: true,
            after: None,
            limit: None,
        };
        let listed = bob.documents(&query).await.unwrap();
        assert_eq!(listed.documents[0].document, gone.document);

        let back = RestoreDocument {
            document: named("Ideas.md"),
            from: gone.version,
            version: Some(first),
            to: Some(path("Back.md")),
            run: None,
        };
        let back = bob.restore_document(&back).await.unwrap();
        assert_eq!(back.change.document.path, path("Back.md"));

        let name = named("Back.md");
        let facts = bob.document(&name, None).await.unwrap();
        let text = bob.document_content(&facts.at).await.unwrap();
        assert_eq!(text, b"One\n\nTwo\n");
        let latest = bob.document_history(&name, None, 2).await.unwrap();
        let earlier = bob.document_history(&name, latest.next, 9).await.unwrap();
        let versions = [latest.versions, earlier.versions].concat();
        let cause = |version: &KnownVersion| version.cause.clone();
        assert_eq!(
            versions.iter().map(cause).collect::<Vec<_>>(),
            [
                VersionCause::WentBack { to: first },
                VersionCause::Removed,
                VersionCause::Moved,
                VersionCause::Edited,
                VersionCause::Written,
            ]
            .map(OrNewer::Known)
        );
        let by = WrittenBy::Member("alice".parse().unwrap());
        assert_eq!(versions[3].authors, [by]);

        let erase = EraseVersions {
            document: name.clone(),
            versions: BTreeSet::from([edited.version]),
        };
        let erased = alice.erase_versions(&erase).await.unwrap();
        assert_eq!(erased.erased, erase.versions);
        let facts = bob.document(&name, Some(edited.version)).await.unwrap();
        assert_eq!(facts.at.shown.sha256, None);
        let read = bob.document_content(&facts.at).await;
        assert_eq!(read.unwrap_err().code(), "text_erased");
    });
}

#[test]
fn a_conflict_is_listed_read_and_settled() {
    let world = world();
    let (alice, bob) = (world.client(&world.alice), world.client(&world.bob));
    run(async {
        for (name, sent) in [("a.md", "note"), ("a.txt", "file")] {
            let sent = |by: &str| format!("{sent}-{by}");
            let new = writing(name, None, &sent("new"));
            let new = alice.write_document(&new, b"One\n".to_vec()).await;
            let from = Some(new.unwrap().version);
            let hers = writing(name, from, &sent("hers"));
            alice
                .write_document(&hers, b"Hers\n".to_vec())
                .await
                .unwrap();
            let his = writing(name, from, &sent("his"));
            let his = bob.write_document(&his, b"His\n".to_vec()).await.unwrap();
            assert_eq!(his.outcome, ChangeOutcome::Unchanged);

            let name = named(name);
            let listed = alice.document_conflicts(Some(&name), false, None).await;
            let listed = listed.unwrap().conflicts.remove(0);
            let editions = listed.conflict.editions.clone().unwrap();
            let is_text = matches!(editions, OrNewer::Known(Editions::Text { .. }));
            let is_file = matches!(editions, OrNewer::Known(Editions::File { .. }));
            assert!(is_text || is_file, "{editions:?}");
            assert_eq!(
                alice.conflict_content(listed.conflict.id).await.unwrap(),
                b"His\n"
            );

            let id = listed.conflict.id;
            let settle = SettleConflict {
                end: ConflictEnd::Taken,
                run: None,
            };
            let settled = alice.settle_conflict(id, &settle).await.unwrap();
            assert_eq!(settled.outcome, ChangeOutcome::Written);
            let all = bob.document_conflicts(None, true, None).await.unwrap();
            let ended = all.conflicts.last().unwrap();
            assert_eq!(ended.conflict.end, Some(ConflictEnd::Taken));
        }
    });
}

#[test]
fn a_document_whose_answer_was_lost_is_sent_again_and_written_once() {
    let world = world();
    let url = yw_test_server::resetting_first_connection(&world.server.url()).unwrap();
    let sending = Client::new(
        ServerUrl::parse(&url).unwrap(),
        Token::parse(&world.bob.token).unwrap(),
        ClientOptions::for_files(),
    );
    let sending = sending.unwrap();
    let bob = world.client(&world.bob);
    run(async {
        let new = writing("a.md", None, "new");
        sending
            .write_document(&new, b"One\n".to_vec())
            .await
            .unwrap();
        let history = bob.document_history(&new.document, None, 9).await;
        assert_eq!(history.unwrap().versions.len(), 1);
    });
}

#[test]
fn a_server_before_the_documents_is_named_too_old() {
    let body = r#"{"error":{"code":"not_found","message":"There is no such route."}}"#;
    let url = yw_test_server::fixed_answer(404, "application/json", body).unwrap();
    let old = client(&url, "yw_token");
    run(async {
        let name = named("a.md");
        let refused = [
            old.document(&name, None).await.unwrap_err(),
            old.write_document(&writing("a.md", None, "new"), Vec::new())
                .await
                .unwrap_err(),
        ];
        for error in refused {
            let server = url.trim_end_matches('/').to_owned();
            assert_eq!(error, ClientError::ServerTooOld { server });
        }
    });
}

#[test]
fn a_reason_or_an_edition_that_only_a_newer_server_knows_does_not_hide_the_rest() {
    let version: KnownVersion = serde_json::from_value(json!({
        "id": 7, "path": "a.md", "authors": [{"member": "bob"}],
        "cause": {"kind": "translated", "into": "uk"},
        "at": "2026-03-02T09:00:00Z", "size": 4, "straightened": false
    }))
    .unwrap();
    let kind = "translated".to_owned();
    assert_eq!(version.cause, OrNewer::Newer { kind });
}

#[test]
fn notes_are_found_by_a_question_and_around_a_document() {
    let world = World::on(TestServer::finding_notes().unwrap());
    let settings = json!({"knowledge": {"enabled": true}});
    world.server.settings(&world.alice, settings).unwrap();
    let alice = world.client(&world.alice);
    run(async {
        for (at, text, sent) in [
            (
                "Plans/Export.md",
                "# Table\n\nAn invoice is a row.\n",
                "one",
            ),
            ("Index.md", "[[Export]]\n", "two"),
        ] {
            let new = writing(at, None, sent);
            let written = alice.write_document(&new, text.into()).await;
            written.unwrap();
        }
    });
    world.server.index_notes().unwrap();
    run(async {
        let search = NotesSearch {
            q: "invoice\nrow & column".to_owned(),
            role: Some(DocumentRole::Living),
            folder: Some(path("Plans")),
            limit: Some(3),
        };
        let found = alice.search_notes(&search).await.unwrap();
        assert_eq!(found.notes.len(), 1);
        assert_eq!(found.notes[0].document.path, path("Plans/Export.md"));
        assert_eq!(found.notes[0].headings, ["Table"]);
        assert_eq!(found.coverage.meaning, "off");

        let around = alice.related_documents(&named("Plans/Export.md")).await;
        let around = around.unwrap();
        assert_eq!(around.related[0].document.path, path("Index.md"));
        assert_eq!(around.related[0].why, ["links_here"]);
    });
}
