use yw_domain::document::{DocumentAuthor, VersionCause};
use yw_domain::run::{RunKey, RunState};

use super::super::ChangeOutcome;
use super::super::testing::{Base, at, fingerprint, key, paragraph, path, refusal};
use super::*;
use crate::use_cases::testing::runs;

fn under(heading: &str, text: &str) -> Edit {
    Edit::Under {
        headings: vec![heading.to_owned()],
        text: text.to_owned(),
    }
}

#[tokio::test]
async fn a_change_of_paragraphs_sent_again_is_made_once() {
    let base = Base::new().await;
    let begun = "# Log\n\nFirst\n";
    let made = base.write(base.alice(), "a.md", None, begun).await.unwrap();
    let id = made.document.id;
    let edit = EditDocument::new(&base.env.deps);
    let input = EditDocumentInput {
        document: at("a.md"),
        edits: vec![under("Log", "Added")],
        key: key("one"),
        run: None,
    };
    let done = edit.execute(base.bob(), input.clone()).await.unwrap();
    assert_eq!(done.outcome, ChangeOutcome::Written);
    let hers = "# Log\n\nFirst\n\nAdded, corrected\n";
    base.write(base.alice(), "a.md", Some(done.version), hers)
        .await
        .unwrap();

    let again = edit.execute(base.bob(), input.clone()).await.unwrap();
    assert_eq!(again.outcome, ChangeOutcome::Existing);
    assert_eq!(again.version, done.version);
    assert_eq!(base.text(id).await, hers);
    let others = [
        vec![under("Log", "Something else")],
        vec![Edit::After {
            paragraph: paragraph(begun, 0),
            text: "Added".to_owned(),
        }],
    ];
    for edits in others {
        let other = EditDocumentInput {
            edits,
            ..input.clone()
        };
        let other = edit.execute(base.bob(), other).await;
        assert_eq!(refusal(other), DocumentRefused::KeyTaken);
    }

    // The same words are added twice by two requests.
    for _ in 0..2 {
        let added = base.edit(base.bob(), "a.md", vec![under("Log", "Added")]);
        assert_eq!(added.await.unwrap().outcome, ChangeOutcome::Written);
    }
    assert_eq!(base.text(id).await, format!("{hers}\nAdded\n\nAdded\n"));
}

#[tokio::test]
async fn all_changes_are_made_of_the_text_as_it_is_or_none() {
    let base = Base::new().await;
    let begun = "First\n\nSecond\n\nThird\n";
    let made = base.write(base.alice(), "a.md", None, begun).await.unwrap();
    let id = made.document.id;
    base.env.advance(time::Duration::MINUTE);
    let hers = "First, hers\n\nSecond\n\nThird\n";
    let hers = base.write(base.alice(), "a.md", Some(made.version), hers);
    let hers = hers.await.unwrap();
    let replace = |number, text: &str| Edit::Replace {
        paragraph: paragraph(begun, number),
        text: text.to_owned(),
    };

    let one_is_gone = vec![replace(1, "Second, his"), replace(0, "First, his")];
    let refused = base.edit(base.bob(), "a.md", one_is_gone).await;
    assert_eq!(refusal(refused).code(), "paragraph_unknown");
    assert_eq!(base.document(id).await.head, hers.version);

    let item = base.env.item("gh:acme/widgets#7").await;
    let run = "r-0123456789ab";
    runs(&base.env, &base.env.bob, run, item, RunState::Implementing).await;
    let run = RunKey::parse(run).unwrap();
    let input = EditDocumentInput {
        document: at("a.md"),
        edits: vec![
            replace(1, "Second,\r\nhis"),
            Edit::Remove {
                paragraph: paragraph(begun, 2),
            },
        ],
        key: base.new_key(),
        run: Some(run.clone()),
    };
    let edit = EditDocument::new(&base.env.deps);
    let done = edit.execute(base.bob(), input).await.unwrap();
    assert_eq!(base.text(id).await, "First, hers\n\nSecond,\nhis\n");
    let versions = base.versions(id).await;
    let version = versions.first().unwrap();
    assert_eq!(
        (version.id, version.previous),
        (done.version, Some(hers.version))
    );
    assert_eq!(
        (&version.cause, &version.run),
        (&VersionCause::Edited, &Some(run))
    );
    let bob = DocumentAuthor::Member(base.bob().member);
    assert_eq!(
        (&version.authors[..], version.was_straightened),
        (&[bob][..], true)
    );
}

#[tokio::test]
async fn paragraphs_are_changed_in_what_others_made_of_the_text_meanwhile() {
    let base = Base::new().await;
    let begun = "First\n\nSecond\n";
    let made = base.write(base.alice(), "a.md", None, begun).await.unwrap();
    let edit = EditDocument::new(&base.meddled("a.md", 1));
    let input = EditDocumentInput {
        document: at("a.md"),
        edits: vec![Edit::Remove {
            paragraph: paragraph(begun, 0),
        }],
        key: base.new_key(),
        run: None,
    };
    edit.execute(base.bob(), input).await.unwrap();
    assert_eq!(base.text(made.document.id).await, "Second\n\nAlice, 1\n");
}

#[tokio::test]
async fn only_a_note_that_is_there_has_paragraphs_to_change() {
    let base = Base::new().await;
    base.write(base.alice(), "a.png", None, "One")
        .await
        .unwrap();
    let edits = || vec![under("Log", "Added")];
    let file = base.edit(base.bob(), "a.png", edits()).await;
    let path = path("a.png");
    assert_eq!(refusal(file), DocumentRefused::NotANote { path });

    let made = base
        .write(base.alice(), "a.md", None, "One\n")
        .await
        .unwrap();
    base.remove(made.document.id).await;
    let removed = base.edit(base.bob(), "a.md", edits()).await;
    assert_eq!(refusal(removed).code(), "document_removed");
    let nowhere = base.edit(base.bob(), "b.md", edits()).await.unwrap_err();
    assert_eq!(nowhere.code(), "not_found");
    assert_eq!(fingerprint("One\n", 0), fingerprint(" One \n", 0));
}
