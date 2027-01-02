use yw_domain::document::{
    ConflictState, ContentDigest, Document, DocumentAuthor, DocumentKind, DocumentVersion,
    Editions, FormerPath, VersionCause,
};
use yw_domain::ids::{DocumentId, VersionId};
use yw_domain::run::{RunKey, RunState};

use super::super::testing::{Base, at, key, path, refusal};
use super::super::{ChangeOutcome, DocumentPlace, Naming};
use super::*;
use crate::error::Missing;
use crate::use_cases::ApplySettings;
use crate::use_cases::testing::{document, runs};

#[tokio::test]
async fn a_request_sent_again_does_nothing_to_what_others_did_since() {
    let begun = "First\n\nSecond\n";
    for (row, before, sent, since) in [
        (
            "an added paragraph",
            begun,
            "First\n\nSecond\n\nThird\n",
            "First\n\nSecond\n\nThird, corrected\n",
        ),
        (
            "a replaced paragraph",
            begun,
            "First\n\nSecond, by Bob\n",
            "First\n\nSecond, corrected\n",
        ),
        (
            "a conflict",
            "First\n\nSecond, by Alice\n",
            "First\n\nSecond, by Bob\n",
            "First\n\nSecond, corrected\n",
        ),
    ] {
        let base = Base::new().await;
        let made = base.write(base.alice(), "a.md", None, begun).await.unwrap();
        let (id, from) = (made.document.id, Some(made.version));
        base.write(base.alice(), "a.md", from, before)
            .await
            .unwrap();
        let input = base.input("a.md", from);
        let done = base.send(base.bob(), input.clone(), sent).await.unwrap();
        base.write(base.alice(), "a.md", Some(done.version), since)
            .await
            .unwrap();
        let versions = base.versions(id).await;
        let conflicts = base.conflicts(id).await;

        let again = base.send(base.bob(), input.clone(), sent).await.unwrap();

        assert_eq!(again.outcome, ChangeOutcome::Existing, "{row}");
        assert_eq!(again.version, done.version, "{row}");
        assert_eq!(again.conflicts, done.conflicts, "{row}");
        assert_eq!(base.text(id).await, since, "{row}");
        assert_eq!(base.versions(id).await, versions, "{row}");
        assert_eq!(base.conflicts(id).await, conflicts, "{row}");
        let other = base.send(base.bob(), input, "Something else\n").await;
        assert_eq!(refusal(other), DocumentRefused::KeyTaken, "{row}");
    }
}

#[tokio::test]
async fn a_new_document_that_is_sent_again_stays_as_it_was_changed_since() {
    let base = Base::new().await;
    let input = base.input("a.md", None);
    let made = base.send(base.bob(), input.clone(), "One\n").await.unwrap();
    let from = Some(made.version);
    base.write(base.alice(), "a.md", from, "Two\n")
        .await
        .unwrap();

    let again = base.send(base.bob(), input.clone(), "One\n").await.unwrap();

    assert_eq!(again.outcome, ChangeOutcome::Existing);
    assert_eq!(again.version, made.version);
    assert_eq!(base.text(made.document.id).await, "Two\n");
    base.remove(made.document.id).await;
    let again = base.send(base.bob(), input, "One\n").await;
    assert_eq!(refusal(again).code(), "document_removed");
}

#[tokio::test]
async fn a_document_is_made_once_at_a_path() {
    let base = Base::new().await;
    let made = base.write(base.alice(), "Decisions/a.md", None, "One\n");
    let made = made.await.unwrap();
    assert_eq!(made.outcome, ChangeOutcome::Written);
    assert_eq!(made.document.path, path("Decisions/a.md"));
    let versions = base.versions(made.document.id).await;
    let [first] = versions.as_slice() else {
        panic!("one version: {versions:?}");
    };
    assert_eq!((first.id, first.previous), (made.version, None));
    assert_eq!(first.authors, [DocumentAuthor::Member(base.alice().member)]);

    let same = base.write(base.bob(), "decisions/A.md", None, "One\n");
    let same = same.await.unwrap();
    assert_eq!(same.outcome, ChangeOutcome::Unchanged);
    assert_eq!(same.document, made.document);
    let other = base.write(base.bob(), "decisions/A.md", None, "Two\n");
    assert_eq!(
        refusal(other.await),
        DocumentRefused::Exists {
            path: path("Decisions/a.md"),
            version: made.version,
        }
    );
    assert_eq!(base.versions(made.document.id).await, versions);
}

#[tokio::test]
async fn a_new_document_is_told_with_those_that_have_or_had_its_name() {
    let base = Base::new().await;
    let write = async |path: &str| {
        let made = base
            .write(base.alice(), path, None, "Text\n")
            .await
            .unwrap();
        let place = DocumentPlace {
            id: made.document.id,
            path: made.document.path,
        };
        (place, made.naming.unwrap(), made.version)
    };
    let (plan, naming, version) = write("Plan.md").await;
    let alone = Naming {
        leads_to: Some(plan.clone()),
        ..Naming::default()
    };
    assert_eq!(naming, alone);
    let left = FormerPath {
        document: plan.id,
        path: path("Old/Idea.md"),
        moved_by: base.alice().member,
        through: version,
        is_rewriting: false,
    };
    put_former_path(&base, &left).await;

    let (_, naming, _) = write("A/Plan.md").await;
    let beside_the_first = Naming {
        others: vec![plan.clone()],
        leads_to: Some(plan.clone()),
        before: Vec::new(),
    };
    assert_eq!(naming, beside_the_first);

    let (idea, naming, _) = write("A/Idea.md").await;
    let once_of_another = Naming {
        others: Vec::new(),
        leads_to: Some(idea.clone()),
        before: vec![plan.clone()],
    };
    assert_eq!(naming, once_of_another);

    let (_, naming, _) = write("B/Idea.md").await;
    let nobody_can_tell = Naming {
        others: vec![idea],
        leads_to: None,
        before: vec![plan],
    };
    assert_eq!(naming, nobody_can_tell);
}

async fn put_former_path(base: &Base, left: &FormerPath) {
    let mut tx = base.env.deps.store.begin().await.unwrap();
    tx.put_former_path(base.env.project, left).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn a_path_that_a_document_left_leads_to_it_and_is_not_free_while_links_say_it() {
    let base = Base::new().await;
    let made = base.write(base.alice(), "New.md", None, "One\n");
    let made = made.await.unwrap();
    let last = base.write(base.alice(), "Other.md", None, "One\n");
    last.await.unwrap();
    let left = FormerPath {
        document: made.document.id,
        path: path("Old.md"),
        moved_by: base.alice().member,
        through: made.version,
        is_rewriting: true,
    };
    put_former_path(&base, &left).await;

    let new = base.write(base.bob(), "Old.md", None, "Two\n").await;
    assert_eq!(
        refusal(new),
        DocumentRefused::BeingRewritten {
            asked: path("Old.md"),
            path: path("New.md"),
            left: 1,
        }
    );
    let changed = base.write(base.bob(), "Old.md", Some(made.version), "Two\n");
    let changed = changed.await.unwrap();
    assert_eq!(changed.document.path, path("New.md"));
    assert_eq!(base.text(made.document.id).await, "Two\n");
}

#[tokio::test]
async fn what_two_people_made_of_one_version_is_all_in_the_document() {
    let base = Base::new().await;
    let made = base.write(base.alice(), "a.md", None, "First\n\nSecond\n");
    let made = made.await.unwrap();
    let (id, from) = (made.document.id, Some(made.version));
    let hers = base.write(base.alice(), "a.md", from, "First, hers\n\nSecond\n");
    let hers = hers.await.unwrap();
    let his = base.write(base.bob(), "a.md", from, "First\n\nSecond, his\n");
    let his = his.await.unwrap();

    assert_eq!(base.text(id).await, "First, hers\n\nSecond, his\n");
    assert_eq!(
        (his.outcome, his.conflicts),
        (ChangeOutcome::Written, vec![])
    );
    let versions = base.versions(id).await;
    let written = |version: &DocumentVersion| {
        let cause = VersionCause::Written;
        assert_eq!(version.cause, cause);
        (version.id, version.previous, version.authors.clone())
    };
    let [alice, bob] = [base.alice(), base.bob()].map(|who| DocumentAuthor::Member(who.member));
    assert_eq!(
        versions.iter().map(written).collect::<Vec<_>>(),
        [
            (his.version, Some(hers.version), vec![bob]),
            (hers.version, from, vec![alice.clone()]),
            (made.version, None, vec![alice]),
        ]
    );
}

#[tokio::test]
async fn a_place_that_both_changed_stays_and_the_other_edition_is_kept() {
    let base = Base::new().await;
    let made = base.write(base.alice(), "a.md", None, "First\n\nSecond\n\nThird\n");
    let made = made.await.unwrap();
    let (id, from) = (made.document.id, Some(made.version));
    let hers = "First\n\nSecond, hers\n\nThird\n";
    let hers = base.write(base.alice(), "a.md", from, hers).await.unwrap();
    let his = "First\n\nSecond, his\n\nThird, his\n";
    let his = base.write(base.bob(), "a.md", from, his).await.unwrap();

    let both = "First\n\nSecond, hers\n\nThird, his\n";
    assert_eq!(base.text(id).await, both);
    let conflicts = base.conflicts(id).await;
    assert_eq!(his.conflicts, conflicts);
    let [conflict] = conflicts.as_slice() else {
        panic!("one conflict: {conflicts:?}");
    };
    assert_eq!(
        (conflict.from, conflict.against),
        (made.version, hers.version)
    );
    let bob = DocumentAuthor::Member(base.bob().member);
    assert_eq!(conflict.authors, [bob]);
    let editions = Editions::Text {
        begins: 7,
        common: "Second\n".to_owned(),
        current: "Second, hers\n".to_owned(),
        other: "Second, his\n".to_owned(),
    };
    assert_eq!(conflict.state, ConflictState::Open(editions));

    // Nothing of a third one goes in, so there is a conflict and no version.
    let also = base.write(
        base.bob(),
        "a.md",
        from,
        "First\n\nSecond, also his\n\nThird\n",
    );
    let also = also.await.unwrap();
    assert_eq!(also.outcome, ChangeOutcome::Unchanged);
    assert_eq!(also.version, his.version);
    let told = base.told().await;
    let told: Vec<_> = told
        .iter()
        .map(|told| (told.version, told.cause.clone(), told.opened.len()))
        .collect();
    assert_eq!(
        told,
        [
            (made.version, Some(VersionCause::Written), 0),
            (hers.version, Some(VersionCause::Written), 0),
            (his.version, Some(VersionCause::Written), 1),
            (his.version, None, 1),
        ]
    );
}

#[tokio::test]
async fn a_text_is_kept_with_plain_ends_of_lines() {
    let base = Base::new().await;
    let sent = "\u{feff}One\r\n\r\nTwo\r\n";
    let made = base.write(base.bob(), "a.md", None, sent).await.unwrap();
    assert_eq!(base.text(made.document.id).await, "One\n\nTwo\n");
    let versions = base.versions(made.document.id).await;
    assert!(versions.iter().all(|version| version.was_straightened));

    let again = base.write(base.bob(), "a.md", Some(made.version), sent);
    let again = again.await.unwrap();
    assert_eq!(again.outcome, ChangeOutcome::Unchanged);
    assert_eq!(base.versions(made.document.id).await, versions);
}

#[tokio::test]
async fn a_text_that_lost_most_of_itself_is_kept_only_when_that_is_meant() {
    let base = Base::new().await;
    let all: Vec<String> = (1..=8).map(|n| format!("Paragraph {n}\n")).collect();
    let made = base.write(base.alice(), "a.md", None, all.join("\n"));
    let made = made.await.unwrap();
    let (id, from) = (made.document.id, Some(made.version));
    let few = all[..3].join("\n");

    let nothing = base.write(base.bob(), "a.md", from, " \n").await;
    assert_eq!(refusal(nothing), DocumentRefused::AllLost);
    let input = base.input("a.md", from);
    let lost = base.send(base.bob(), input.clone(), &few).await;
    assert_eq!(refusal(lost), DocumentRefused::TextLost { gone: 5, had: 8 });
    assert_eq!(base.document(id).await.head, made.version);

    let accepts_loss = true;
    let input = WriteDocumentInput {
        accepts_loss,
        ..input
    };
    base.send(base.bob(), input, &few).await.unwrap();
    assert_eq!(base.text(id).await, few);
}

#[tokio::test]
async fn a_change_made_while_a_text_is_put_in_is_not_lost() {
    // Reading what was sent is one piece of work. Reading the links of the texts and putting it in are two more
    // each time.
    for (times, is_kept) in [(2, true), (1 + 2 * MOST_TRIES, false)] {
        let base = Base::new().await;
        let made = base.write(base.alice(), "a.md", None, "First\n\nSecond\n");
        let made = made.await.unwrap();
        let write = WriteDocument::new(&base.meddled("a.md", times));
        let input = base.input("a.md", Some(made.version));
        let sent = b"First, his\n\nSecond\n".to_vec();

        let written = write.execute(base.bob(), input, sent).await;

        let text = base.text(made.document.id).await;
        if is_kept {
            assert_eq!(written.unwrap().outcome, ChangeOutcome::Written);
            assert_eq!(text, "First, his\n\nSecond\n\nAlice, 2\n\nAlice, 1\n");
        } else {
            assert_eq!(refusal(written), DocumentRefused::Busy);
            assert!(text.starts_with("First\n") && text.ends_with("Alice, 1\n"));
        }
    }
}

#[tokio::test]
async fn a_version_that_cannot_be_gone_on_from_is_refused() {
    let base = Base::new().await;
    let write = async |path: &str, from, text: &str| {
        let written = base.write(base.alice(), path, from, text).await;
        written.unwrap()
    };
    let first = write("a.md", None, "One\n").await;
    let second = write("a.md", Some(first.version), "Two\n").await;
    write("b.md", None, "One\n").await;
    let id = first.document.id;
    let from = Some(first.version);

    let elsewhere = base.write(base.bob(), "b.md", from, "Three\n").await;
    let version = first.version;
    let at_a = path("a.md");
    let refused = DocumentRefused::VersionElsewhere {
        version,
        path: at_a.clone(),
    };
    assert_eq!(refusal(elsewhere), refused);

    let unknown = VersionId(9_999);
    let nowhere = base.write(base.bob(), "a.md", Some(unknown), "Three\n");
    let nowhere = nowhere.await.unwrap_err();
    let missing = Missing::DocumentVersion(unknown);
    assert!(matches!(nowhere, AppError::NotFound(found) if found == missing));

    base.erase(id, first.version).await;
    let erased = base.write(base.bob(), "a.md", from, "Three\n").await;
    assert_eq!(refusal(erased), DocumentRefused::TextErased { version });

    let version = base.remove(id).await.version;
    let from = Some(second.version);
    let removed = base.write(base.bob(), "a.md", from, "Three\n").await;
    let refused = DocumentRefused::Removed {
        path: at_a,
        version,
    };
    assert_eq!(refusal(removed), refused);
}

#[tokio::test]
async fn what_is_too_large_or_no_text_is_refused() {
    let base = Base::new().await;
    let write = WriteDocument::new(&base.env.deps);
    for (name, kind) in [("a.md", DocumentKind::Note), ("a.png", DocumentKind::File)] {
        let input = base.input(name, None);
        let most = kind.most_bytes();
        let told = write.announce(base.bob(), &input, Some(most)).await;
        assert_eq!(told.unwrap(), most);
        let told = write.announce(base.bob(), &input, Some(most + 1)).await;
        assert_eq!(told.unwrap_err().code(), "document_too_large");
        let sent = vec![b'a'; usize::try_from(most).unwrap() + 1];
        let written = write.execute(base.bob(), input, sent).await;
        assert_eq!(refusal(written), DocumentRefused::TooLarge { kind });
    }
    let no_text = base.write(base.bob(), "a.md", None, [0xff, 0xfe]).await;
    assert_eq!(refusal(no_text), DocumentRefused::NotText);

    // Each of two texts is small enough, and what both make is not.
    let made = base.write(base.alice(), "a.md", None, "First\n\nSecond\n");
    let from = Some(made.await.unwrap().version);
    let long = "long ".repeat(120_000);
    let hers = base.write(base.alice(), "a.md", from, format!("{long}\n\nSecond\n"));
    hers.await.unwrap();
    let his = base.write(base.bob(), "a.md", from, format!("First\n\n{long}\n"));
    let kind = DocumentKind::Note;
    assert_eq!(refusal(his.await), DocumentRefused::TooLarge { kind });
}

#[tokio::test]
async fn documents_are_written_by_people_of_a_project_that_has_them() {
    let base = Base::new().await;
    let env = &base.env;
    let run = RunKey::parse("r-0123456789ab").unwrap();
    let item = env.item("gh:acme/widgets#7").await;
    runs(
        env,
        &env.bob,
        "r-0123456789ab",
        item,
        RunState::Implementing,
    )
    .await;
    let input = WriteDocumentInput {
        run: Some(run.clone()),
        ..base.input("a.md", None)
    };

    let written = base.send(&env.importer, input.clone(), "One\n").await;
    assert!(matches!(written, Err(AppError::Forbidden)));
    let written = base.send(base.alice(), input.clone(), "One\n").await;
    let missing = Missing::Run(run.clone());
    assert!(matches!(written, Err(AppError::NotFound(found)) if found == missing));
    let written = base.send(base.bob(), input, "One\n").await.unwrap();
    let [version] = &base.versions(written.document.id).await[..] else {
        panic!("one version");
    };
    assert_eq!(version.run, Some(run.clone()));
    let told = base.told().await;
    assert_eq!(
        told.iter().map(|told| told.run.clone()).collect::<Vec<_>>(),
        [Some(run)]
    );

    let not_offered = Dependencies {
        trial_knowledge: false,
        ..env.fakes.dependencies()
    };
    let write = WriteDocument::new(&not_offered);
    let written = write.execute(base.bob(), base.input("b.md", None), b"One\n".to_vec());
    assert_eq!(refusal(written.await), DocumentRefused::Off);
    let settings = ApplySettings::new(&env.deps);
    let off = document(r#"{"knowledge": {"enabled": false}}"#);
    settings.execute(base.alice(), off).await.unwrap();
    let written = base.write(base.bob(), "b.md", None, "One\n").await;
    assert_eq!(refusal(written), DocumentRefused::Off);
}

#[tokio::test]
async fn files_of_two_people_are_both_kept_as_long_as_there_is_room() {
    let base = Base::new().await;
    let limited = Dependencies {
        files_limit: 11,
        ..base.env.fakes.dependencies()
    };
    let write = WriteDocument::new(&limited);
    let send = async |who, name: &str, from, sent: &[u8]| {
        let input = base.input(name, from);
        write.execute(who, input, sent.to_vec()).await
    };
    let made = send(base.alice(), "a.png", None, b"one").await.unwrap();
    let from = Some(made.version);
    let hers = send(base.alice(), "a.png", from, b"hers").await.unwrap();
    assert_eq!(hers.outcome, ChangeOutcome::Written);
    let his = send(base.bob(), "a.png", from, b"his!").await.unwrap();
    assert_eq!(his.outcome, ChangeOutcome::Unchanged);
    let [conflict] = his.conflicts.as_slice() else {
        panic!("one conflict: {:?}", his.conflicts);
    };
    let ConflictState::Open(Editions::File { other }) = &conflict.state else {
        panic!("a file: {conflict:?}");
    };
    assert_eq!(file(&base, other).await.as_deref(), Some(&b"his!"[..]));
    let same = send(base.bob(), "a.png", from, b"hers").await.unwrap();
    assert_eq!(
        (same.outcome, same.conflicts),
        (ChangeOutcome::Unchanged, vec![])
    );

    let (limit, used) = (11, 11);
    let full = send(base.bob(), "b.png", None, b"!").await;
    assert_eq!(refusal(full), DocumentRefused::FilesFull { limit, used });
    let held = send(base.bob(), "b.png", None, b"his!").await.unwrap();
    assert_eq!(held.outcome, ChangeOutcome::Written);
}

async fn file(base: &Base, digest: &ContentDigest) -> Option<Vec<u8>> {
    let mut tx = base.env.deps.store.read().await.unwrap();
    let file = tx.document_file(base.env.project, digest).await;
    file.unwrap()
}

#[tokio::test]
async fn a_version_has_a_higher_id_than_all_before_it() {
    let base = Base::new().await;
    let made = base
        .write(base.alice(), "a.md", None, "One\n")
        .await
        .unwrap();
    // It came from a server whose clock runs ahead.
    let ahead = VersionId(1_000_000);
    let arrived = Document {
        id: DocumentId(900),
        path: path("b.md"),
        head: ahead,
        removed_at: None,
    };
    let [version] = &base.versions(made.document.id).await[..] else {
        panic!("one version");
    };
    let version = DocumentVersion {
        id: ahead,
        document: arrived.id,
        path: arrived.path.clone(),
        ..version.clone()
    };
    let project = base.env.project;
    let mut tx = base.env.deps.store.begin().await.unwrap();
    tx.insert_document(project, &arrived).await.unwrap();
    let text = VersionContent::Text("One\n".to_owned());
    tx.insert_version(project, &version, text).await.unwrap();
    tx.commit().await.unwrap();

    let input = WriteDocumentInput {
        document: at("a.md"),
        key: key("after"),
        ..base.input("a.md", Some(made.version))
    };
    let after = base.send(base.alice(), input, "Two\n").await.unwrap();
    assert_eq!(after.version, VersionId(1_000_001));
}
