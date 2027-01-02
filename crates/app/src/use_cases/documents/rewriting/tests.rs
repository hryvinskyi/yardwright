use yw_domain::document::{ConflictState, Editions};
use yw_domain::handle::Handle;
use yw_domain::member::Role;

use super::super::admission::MOST_AT_ONCE;
use super::super::testing::{Base, path, refusal};
use super::super::{ChangeOutcome, DocumentPlace};
use super::*;
use crate::use_cases::testing::document;
use crate::use_cases::{ApplySettings, RemoveMember};

const ALL_KINDS: &str = "---\nsee: \"[[Fees]]\"\n---\n[[Fees]], [[Notes/Fees#Late|late ones]] and [these](../Notes/Fees.md)\n\n[[Other]]\n";

/// Some notes with a link to `Fees`, as many as a pass looks through at once and ten more.
async fn many(base: &Base) -> Vec<DocumentId> {
    let mut many = Vec::new();
    for number in 0..MOST_NOTES + 10 {
        many.push(base.begin(&format!("n{number}.md"), "[[Fees]]\n").await);
    }
    many
}

#[tokio::test]
async fn every_link_to_a_moved_document_gets_its_new_name() {
    let base = Base::new().await;
    let id = base.begin("Notes/Fees.md", "One\n").await;
    base.begin("Notes/Other.md", "One\n").await;
    let index = base.begin("Lists/Index.md", ALL_KINDS).await;
    let apart = base.begin("Lists/Apart.md", "[[Other]] and Fees\n").await;

    base.put_at(base.bob(), id, "Money/Charges.md")
        .await
        .unwrap();

    // The old path leads to the document at once.
    let from = base.document(id).await.head;
    let written = base.write(base.alice(), "Notes/Fees.md", Some(from), "Two\n");
    assert_eq!(written.await.unwrap().document.id, id);
    base.rewrite_links().await;

    let new = "---\nsee: \"[[Charges]]\"\n---\n[[Charges]], [[Money/Charges#Late|late ones]] and [these](../Money/Charges.md)\n\n[[Other]]\n";
    assert_eq!(base.text(index).await, new);
    let versions = base.versions(index).await;
    let latest = versions.first().unwrap();
    let cause = VersionCause::LinksRewritten {
        of: BTreeSet::from([id]),
    };
    let bob = vec![DocumentAuthor::Member(base.bob().member)];
    assert_eq!(versions.len(), 2);
    assert_eq!((&latest.cause, &latest.authors), (&cause, &bob));
    let told = base.told().await.pop().unwrap();
    assert_eq!(
        (told.version, told.cause, told.authors),
        (latest.id, Some(cause), bob)
    );
    assert_eq!(base.versions(apart).await.len(), 1);
}

#[tokio::test]
async fn an_old_name_is_nobodys_while_links_say_it_and_free_afterwards() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", "One\n").await;
    base.begin("Index.md", "[[Fees]]\n").await;
    let other = base.begin("Other.md", "One\n").await;
    base.put_at(base.alice(), id, "Charges.md").await.unwrap();

    for asked in ["Fees.md", "Notes/fees.md"] {
        let being = DocumentRefused::BeingRewritten {
            asked: path(asked),
            path: path("Charges.md"),
            left: 3,
        };
        let new = base.write(base.bob(), asked, None, "Two\n").await;
        assert_eq!(refusal(new), being);
        let moved = base.put_at(base.bob(), other, asked).await;
        assert_eq!(refusal(moved), being);
    }

    base.rewrite_links().await;
    let new = base.write(base.bob(), "Fees.md", None, "Two\n").await;
    let naming = new.unwrap().naming.unwrap();
    let place = DocumentPlace {
        id,
        path: path("Charges.md"),
    };
    assert_eq!(naming.before, [place]);
    // The path is the new one's alone now.
    let gone = base.put_at(base.alice(), id, "Notes/Costs.md").await;
    assert_eq!(gone.unwrap().document.id, id);
    let fees = base.write(base.bob(), "Fees.md", None, "Two\n").await;
    assert_ne!(fees.unwrap().document.id, id);
}

#[tokio::test]
async fn a_note_that_gets_the_old_name_during_the_pass_is_looked_at_again() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", "One\n").await;
    let index = base.begin("Index.md", "[[Fees]]\n").await;
    base.put_at(base.alice(), id, "Charges.md").await.unwrap();

    let written = ["again [[Fees]]", "and [[Fees]] again"].map(str::to_owned);
    let rewrite = RewriteDocumentLinks::new(&base.meddled_with("Index.md", written));
    rewrite.execute().await.unwrap();

    let text = "[[Charges]]\n\nagain [[Charges]]\n\nand [[Charges]] again\n";
    assert_eq!(base.text(index).await, text);
    // The pass wrote it once, as it had not stored what it made of an earlier text.
    let versions = base.versions(index).await;
    let of_links = |cause: &VersionCause| matches!(cause, VersionCause::LinksRewritten { .. });
    let rewritten = versions.iter().filter(|version| of_links(&version.cause));
    assert_eq!(rewritten.count(), 1);
}

#[tokio::test]
async fn a_pass_that_was_cut_off_goes_on_where_it_stopped() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", "One\n").await;
    let many = many(&base).await;
    base.put_at(base.alice(), id, "Charges.md").await.unwrap();
    let desk = Desk::new(&base.env.deps);
    let project = base.env.project;
    let paths = async || {
        let mut tx = base.env.deps.store.read().await.unwrap();
        tx.rewriting_paths(project).await.unwrap()
    };

    let further = desk.look_through(project, &paths().await).await.unwrap();

    let further = further.unwrap();
    assert_eq!(paths().await, further);
    let half = usize::try_from(MOST_NOTES).unwrap();
    assert_eq!(base.text(many[half - 1]).await, "[[Charges]]\n");
    assert_eq!(base.text(many[half]).await, "[[Fees]]\n");
    base.rewrite_links().await;
    for note in many {
        assert_eq!(base.text(note).await, "[[Charges]]\n");
        assert_eq!(base.versions(note).await.len(), 2);
    }
}

#[tokio::test]
async fn links_get_the_last_name_whatever_became_of_the_document_during_the_pass() {
    for (row, steps, last) in [
        ("moved on", &["Costs.md"][..], "[[Costs]]\n"),
        ("moved back", &["Fees.md"], "[[Fees]]\n"),
        ("removed", &["-"], "[[Charges]]\n"),
        ("moved on and removed", &["Costs.md", "-"], "[[Costs]]\n"),
    ] {
        let base = Base::new().await;
        let id = base.begin("Fees.md", "One\n").await;
        let many = many(&base).await;
        base.put_at(base.alice(), id, "Charges.md").await.unwrap();
        let project = base.env.project;
        let mut tx = base.env.deps.store.read().await.unwrap();
        let paths = tx.rewriting_paths(project).await.unwrap();
        drop(tx);
        let desk = Desk::new(&base.env.deps);
        desk.look_through(project, &paths).await.unwrap();

        for step in steps {
            if *step == "-" {
                base.remove(id).await;
            } else {
                base.put_at(base.alice(), id, step).await.unwrap();
            }
        }

        base.rewrite_links().await;
        for note in many {
            assert_eq!(base.text(note).await, last, "{row}");
        }
    }
}

#[tokio::test]
async fn a_change_from_before_the_links_were_rewritten_stands_against_none_of_them() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", "One\n").await;
    let index = base.begin("Index.md", "See [[Fees]].\n\nMore\n").await;
    let from = Some(base.document(index).await.head);
    base.put_at(base.alice(), id, "Notes/Charges.md")
        .await
        .unwrap();
    base.rewrite_links().await;

    let his = "Do see [[Fees]].\n\nMore\n";
    let his = base.write(base.bob(), "Index.md", from, his).await.unwrap();

    assert_eq!(
        (his.outcome, his.conflicts),
        (ChangeOutcome::Written, vec![])
    );
    let text = "Do see [[Charges]].\n\nMore\n";
    assert_eq!(base.text(index).await, text);

    // Two people's changes of the place are a conflict, and what it says is told by the new names.
    let hers = "Never see [[Fees]].\n\nMore\n";
    let hers = base.write(base.alice(), "Index.md", from, hers).await;
    let conflict = hers.unwrap().conflicts.remove(0);
    let ConflictState::Open(Editions::Text {
        begins,
        common,
        current,
        other,
    }) = conflict.state
    else {
        panic!("an open conflict of texts");
    };
    assert_eq!(begins, 0);
    assert_eq!(
        [common, current, other],
        [
            "See [[Charges]].\n",
            "Do see [[Charges]].\n",
            "Never see [[Charges]].\n"
        ]
    );

    // What somebody sends without a change of their own makes no version.
    let same = "See [[Fees]].\n\nMore\n";
    let same = base
        .write(base.bob(), "Index.md", from, same)
        .await
        .unwrap();
    assert_eq!(same.outcome, ChangeOutcome::Unchanged);
}

#[tokio::test]
async fn a_path_that_a_link_cannot_leave_stays_the_documents() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", "One\n").await;
    let text = "---\nby: [[Fees]]\n---\n[[Fees]]\n";
    let index = base.begin("Index.md", text).await;
    base.put_at(base.alice(), id, "@charges.md").await.unwrap();
    base.rewrite_links().await;
    let said = base.text(index).await;
    assert_eq!(said, "---\nby: [[Fees]]\n---\n[[@charges]]\n");

    let linked = DocumentRefused::PathLinked {
        asked: path("Fees.md"),
        path: path("@charges.md"),
        within: vec![path("Index.md")],
    };
    let new = base.write(base.bob(), "Fees.md", None, "Two\n").await;
    assert_eq!(refusal(new), linked);

    // Once somebody writes the link anew, the path is free.
    base.overwrite(base.alice(), "Index.md", index, "[[@charges]]\n")
        .await;
    let new = base.write(base.bob(), "Fees.md", None, "Two\n").await;
    new.unwrap();
}

#[tokio::test]
async fn whoever_takes_an_old_path_has_the_notes_changed_since_looked_through_first() {
    for (since, is_done_at_once) in [(1, true), (MOST_AT_ONCE + 1, false)] {
        let base = Base::new().await;
        let id = base.begin("Fees.md", "One\n").await;
        base.put_at(base.alice(), id, "Charges.md").await.unwrap();
        base.rewrite_links().await;
        let mut late = Vec::new();
        for number in 0..since {
            let note = base.begin(&format!("n{number}.md"), "[[Fees]]\n").await;
            late.push(note);
        }

        let new = base.write(base.bob(), "Fees.md", None, "Two\n").await;

        if is_done_at_once {
            new.unwrap();
        } else {
            let being = DocumentRefused::BeingRewritten {
                asked: path("Fees.md"),
                path: path("Charges.md"),
                left: since,
            };
            assert_eq!(refusal(new), being);
            base.rewrite_links().await;
            let new = base.write(base.bob(), "Fees.md", None, "Two\n").await;
            new.unwrap();
        }
        for note in late {
            assert_eq!(base.text(note).await, "[[Charges]]\n", "{since}");
        }
    }
}

#[tokio::test]
async fn a_pass_stands_still_while_the_knowledge_base_is_off() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", "One\n").await;
    let index = base.begin("Index.md", "[[Fees]]\n").await;
    base.put_at(base.alice(), id, "Charges.md").await.unwrap();
    let settings = ApplySettings::new(&base.env.deps);
    let turn = async |is_on: bool| {
        let new = document(&format!(r#"{{"knowledge": {{"enabled": {is_on}}}}}"#));
        settings.execute(base.alice(), new).await.unwrap();
    };

    turn(false).await;
    let rewrite = RewriteDocumentLinks::new(&base.env.deps);
    rewrite.execute().await.unwrap();
    assert_eq!(base.text(index).await, "[[Fees]]\n");

    turn(true).await;
    base.rewrite_links().await;
    assert_eq!(base.text(index).await, "[[Charges]]\n");
}

#[tokio::test]
async fn a_text_with_links_to_what_several_people_moved_is_theirs_together() {
    let base = Base::new().await;
    let carol = base.env.signed_in("carol", Role::Member).await;
    let mut moved = BTreeSet::new();
    for (who, name) in [(base.alice(), "A"), (base.bob(), "B"), (&carol, "C")] {
        let id = base.begin(&format!("{name}.md"), "One\n").await;
        moved.insert(id);
        let to = format!("{name}{name}.md");
        base.put_at(who, id, &to).await.unwrap();
    }
    let index = base.begin("Index.md", "[[A]], [[B]] and [[C]]\n").await;
    let remove = RemoveMember::new(&base.env.deps);
    let carol = Handle::parse("carol").unwrap();
    remove.execute(base.alice(), &carol).await.unwrap();

    base.rewrite_links().await;

    assert_eq!(base.text(index).await, "[[AA]], [[BB]] and [[CC]]\n");
    let latest = base.versions(index).await.remove(0);
    let present = [base.alice(), base.bob()].map(|who| DocumentAuthor::Member(who.member));
    assert_eq!(latest.authors, present);
    assert_eq!(latest.cause, VersionCause::LinksRewritten { of: moved });
}
