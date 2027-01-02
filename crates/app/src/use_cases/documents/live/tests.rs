use std::collections::{BTreeSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use time::Duration;

use yw_domain::document::{ConflictEnd, DocumentAuthor, VersionCause};
use yw_domain::member::Role;
use yw_joint_text::{JointText, Put, Writer};
use yw_notes::Edit;

use super::super::testing::{Base, at, paragraph, path, refusal};
use super::super::{
    DocumentChange, EditDocument, EditDocumentInput, EraseDocumentTexts, EraseDocumentTextsInput,
    ErasedTexts, MadeFrom, ReadDocuments, RejoinDocument, RejoinDocumentInput, RemoveDocument,
    RemoveDocumentInput, RestoreDocument, RestoreDocumentInput, SettleConflictInput,
    SettleDocumentConflict, WriteDocument,
};
use super::gathering::{LONGEST, QUIET};
use super::*;
use crate::actor::Actor;
use crate::ports::{Store, StoreResult, Tx};
use crate::records::DocumentAt;
use crate::use_cases::{
    CloseUiSession, OpenUiSession, RevokeToken, UI_SESSION_LIFETIME, testing::new_member,
};
use crate::use_cases::{CreateMember, CreateMemberInput};

const SPEC: &str = "# Fees\n\nThe fee is ten euro.\n\nIt is due on Friday.\n";

/// A document that somebody has open.
struct Program {
    id: DocumentId,
    lineage: u64,
    by: SignedIn,
    text: JointText,
}

impl Program {
    async fn open(base: &Base, who: &Actor, id: DocumentId, writer: u64) -> Self {
        let live = opened(base, id).await;
        let edits = live.edits.iter().map(|edit| edit.change.as_slice());
        Self {
            id,
            lineage: live.state.mark.lineage,
            by: SignedIn {
                actor: who.clone(),
                session: None,
            },
            text: JointText::kept(&live.state.state, edits, Writer::of(writer)).unwrap(),
        }
    }

    /// Writes `new` in place of `old`, which the text has once.
    fn types(&self, old: &str, new: &str) -> LiveWriting {
        let text = self.text.text().unwrap();
        let begins = text.find(old).unwrap();
        let put = Put {
            at: begins..begins + old.len(),
            text: new.to_owned(),
        };
        LiveWriting {
            document: self.id,
            lineage: self.lineage,
            by: self.by.clone(),
            change: self.text.replace(&[put]).unwrap().unwrap(),
        }
    }
}

async fn opened(base: &Base, id: DocumentId) -> LiveDocument {
    let write = WriteLive::new(&base.env.deps);
    write.open(base.env.project, id).await.unwrap()
}

/// What somebody reads who opens the document.
async fn live_text(base: &Base, id: DocumentId) -> String {
    let who = base.alice();
    let program = Program::open(base, who, id, 99).await;
    program.text.text().unwrap()
}

async fn keep(base: &Base, written: Vec<LiveWriting>) -> Vec<Result<(), LiveRefused>> {
    let write = WriteLive::new(&base.env.deps);
    write.execute(base.env.project, written).await.unwrap()
}

async fn kept(base: &Base, written: LiveWriting) {
    assert_eq!(keep(base, vec![written]).await, [Ok(())]);
}

async fn gather_due(base: &Base) {
    let gather = GatherLiveDocuments::new(&base.env.deps);
    gather.execute().await.unwrap();
}

fn causes(versions: &[yw_domain::document::DocumentVersion]) -> Vec<&VersionCause> {
    versions.iter().map(|version| &version.cause).collect()
}

type Deed = Pin<Box<dyn Future<Output = ()> + Send>>;

/// A store in which something else is done right before its next transactions that write.
struct Interrupted {
    store: Arc<dyn Store>,
    before: Mutex<VecDeque<Deed>>,
}

#[async_trait]
impl Store for Interrupted {
    async fn begin(&self) -> StoreResult<Box<dyn Tx>> {
        let deed = self.before.lock().unwrap().pop_front();
        if let Some(deed) = deed {
            deed.await;
        }
        self.store.begin().await
    }

    async fn read(&self) -> StoreResult<Box<dyn Tx>> {
        self.store.read().await
    }
}

/// The same project, where `deed` is done right before the next transaction that writes.
fn interrupted(base: &Base, deed: impl Future<Output = ()> + Send + 'static) -> Dependencies {
    let before = VecDeque::from([Box::pin(deed) as Deed]);
    Dependencies {
        store: Arc::new(Interrupted {
            store: base.env.deps.store.clone(),
            before: Mutex::new(before),
        }),
        ..base.env.deps.clone()
    }
}

/// Somebody writes this live right before that transaction.
fn written_meanwhile(base: &Base, writing: LiveWriting) -> Dependencies {
    let (write, project) = (WriteLive::new(&base.env.deps), base.env.project);
    interrupted(base, async move {
        let kept = write.execute(project, vec![writing]).await.unwrap();
        assert_eq!(kept, [Ok(())]);
    })
}

async fn agent_edits(base: &Base, deps: &Dependencies, text: &str) -> DocumentChange {
    let input = EditDocumentInput {
        document: at("Fees.md"),
        edits: vec![Edit::Replace {
            paragraph: paragraph(text, 0),
            text: "The fee is twelve euro.".to_owned(),
        }],
        key: base.new_key(),
        run: None,
    };
    let edit = EditDocument::new(deps);
    edit.execute(base.alice(), input).await.unwrap()
}

#[tokio::test]
async fn what_was_written_live_is_a_version_before_somebody_else_changes_the_document() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", SPEC).await;
    let alice = Program::open(&base, base.alice(), id, 1).await;
    let bob = Program::open(&base, base.bob(), id, 2).await;
    let by_bob = bob.types("Friday", "Monday");
    let by_alice = alice.types("ten euro", "ten euro each");
    assert_eq!(keep(&base, vec![by_bob, by_alice]).await, [Ok(()), Ok(())]);
    let live = "# Fees\n\nThe fee is ten euro each.\n\nIt is due on Monday.\n";

    agent_edits(&base, &base.env.deps, live).await;

    let versions = base.versions(id).await;
    let all = [
        &VersionCause::Edited,
        &VersionCause::Live,
        &VersionCause::Written,
    ];
    assert_eq!(causes(&versions), all);
    let [bob_id, alice_id] =
        [base.bob(), base.alice()].map(|who| DocumentAuthor::Member(who.member));
    assert_eq!(versions[1].authors, [bob_id, alice_id]);
    let told = base.told().await;
    assert_eq!(
        (told[1].version, &told[1].cause, &told[1].authors),
        (
            versions[1].id,
            &Some(VersionCause::Live),
            &versions[1].authors
        )
    );
    let now = "# Fees\n\nThe fee is twelve euro.\n\nIt is due on Monday.\n";
    assert_eq!(base.text(id).await, now);
    assert_eq!(live_text(&base, id).await, now);
}

#[tokio::test]
async fn a_change_made_while_somebody_writes_live_is_stored_and_both_stay() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", SPEC).await;
    let bob = Program::open(&base, base.bob(), id, 2).await;
    let deps = written_meanwhile(&base, bob.types("The fee", "The fee for guests"));

    agent_edits(&base, &deps, SPEC).await;

    assert_eq!(base.versions(id).await.len(), 2);
    let both = "# Fees\n\nThe fee for guests is twelve euro.\n\nIt is due on Friday.\n";
    assert_eq!(live_text(&base, id).await, both);
    kept(&base, bob.types("Friday", "Monday")).await;
    base.env.advance(QUIET);
    gather_due(&base).await;
    assert_eq!(base.text(id).await, both.replace("Friday", "Monday"));
    assert_eq!(live_text(&base, id).await, base.text(id).await);
}

#[tokio::test]
async fn a_document_is_not_removed_over_what_was_just_written_into_it() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", SPEC).await;
    let from = base.document(id).await.head;
    let bob = Program::open(&base, base.bob(), id, 2).await;
    let deps = written_meanwhile(&base, bob.types("Friday", "Monday"));
    let input = RemoveDocumentInput {
        document: at("Fees.md"),
        from,
        run: None,
    };

    let refused = RemoveDocument::new(&deps)
        .execute(base.alice(), input)
        .await;

    let there = base.document(id).await;
    let outdated = DocumentRefused::Outdated {
        path: there.path,
        version: there.head,
    };
    assert_eq!(refusal(refused), outdated);
    assert_eq!(base.text(id).await, SPEC.replace("Friday", "Monday"));
}

#[tokio::test]
async fn a_version_is_put_into_the_joint_text_once_though_two_do_it() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", SPEC).await;
    opened(&base, id).await;
    let text = SPEC.replace("ten", "twelve");
    base.overwrite(base.alice(), "Fees.md", id, &text).await;
    let (other, project) = (WriteLive::new(&base.env.deps), base.env.project);
    let deps = interrupted(&base, async move {
        other.open(project, id).await.unwrap();
    });

    let live = WriteLive::new(&deps).open(project, id).await.unwrap();

    assert_eq!(live, opened(&base, id).await);
    assert_eq!(live_text(&base, id).await, text);
}

#[tokio::test]
async fn what_somebody_writes_who_may_not_any_more_is_refused_alone() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", SPEC).await;
    let member = CreateMemberInput {
        member: new_member("carol"),
        role: Role::Member,
    };
    let create = CreateMember::new(&base.env.deps);
    let carol = create.execute(base.alice(), member).await.unwrap();
    let mut programs = Vec::new();
    for writer in 1..=3 {
        let open = OpenUiSession::new(&base.env.deps);
        let session = open.execute(carol.token.expose(), None).await.unwrap();
        let mut program = Program::open(&base, &session.actor, id, writer).await;
        program.by.session = Some(base.env.deps.hasher.hash(&session.secret));
        programs.push((program, session));
    }
    let [(left, closed), (stays, _), (by_token, _)] =
        <[_; 3]>::try_from(programs).unwrap_or_else(|_| panic!("three programs"));
    let by_token = Program {
        by: SignedIn {
            session: None,
            ..by_token.by
        },
        ..by_token
    };
    let close = CloseUiSession::new(&base.env.deps);
    close.execute(closed.secret.expose()).await.unwrap();
    let writings = || {
        vec![
            left.types("Friday", "never"),
            stays.types("# Fees", "# All fees"),
            by_token.types("ten", "twelve"),
        ]
    };

    let kept = keep(&base, writings()).await;

    assert_eq!(kept, [Err(LiveRefused::SignedOut), Ok(()), Ok(())]);
    let text = "# All fees\n\nThe fee is twelve euro.\n\nIt is due on Friday.\n";
    assert_eq!(live_text(&base, id).await, text);

    base.env.advance(UI_SESSION_LIFETIME + Duration::SECOND);
    let kept = keep(
        &base,
        vec![stays.types("All", "No"), by_token.types("twelve", "six")],
    );
    assert_eq!(kept.await, [Err(LiveRefused::SignedOut), Ok(())]);

    let revoke = RevokeToken::new(&base.env.deps);
    let prefix = carol.token.prefix();
    revoke.execute(base.alice(), prefix).await.unwrap();
    let bob = Program::open(&base, base.bob(), id, 9).await;
    let kept = keep(
        &base,
        vec![by_token.types("six", "one"), bob.types("euro", "crowns")],
    );
    assert_eq!(kept.await, [Err(LiveRefused::SignedOut), Ok(())]);
    let importer = Program::open(&base, &base.env.importer, id, 10).await;
    let kept = keep(&base, vec![importer.types("crowns", "euro")]).await;
    assert_eq!(kept, [Err(LiveRefused::SignedOut)]);
}

#[tokio::test]
async fn nothing_is_written_into_a_document_that_takes_nothing() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", SPEC).await;
    let gone = base.begin("Gone.md", SPEC).await;
    let other = base.begin("Other.md", SPEC).await;
    let bob = Program::open(&base, base.bob(), id, 2).await;
    let removed = Program::open(&base, base.bob(), gone, 3).await;
    base.remove(gone).await;
    let typed = bob.types("ten", "twelve");
    let anew = LiveWriting {
        lineage: typed.lineage + 1,
        ..typed.clone()
    };
    let never_opened = LiveWriting {
        document: other,
        ..typed.clone()
    };
    let written = vec![removed.types("ten", "two"), anew, never_opened, typed];
    assert_eq!(
        keep(&base, written).await,
        [
            Err(LiveRefused::Removed),
            Err(LiveRefused::BegunAnew),
            Err(LiveRefused::BegunAnew),
            Ok(())
        ]
    );

    let typed = bob.types("euro", "crowns");
    let off = Dependencies {
        trial_knowledge: false,
        ..base.env.deps.clone()
    };
    let write = WriteLive::new(&off);
    let kept = write.execute(base.env.project, vec![typed.clone()]);
    assert_eq!(kept.await.unwrap(), [Err(LiveRefused::Off)]);
    base.env.move_away(None).await;
    assert_eq!(
        keep(&base, vec![typed]).await,
        [Err(LiveRefused::ProjectClosed)]
    );
}

#[tokio::test]
async fn what_was_written_becomes_a_version_after_a_pause_or_ten_minutes() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", SPEC).await;
    let bob = Program::open(&base, base.bob(), id, 2).await;
    kept(&base, bob.types("ten", "0")).await;
    base.env.advance(QUIET - Duration::SECOND);
    gather_due(&base).await;
    assert_eq!(base.versions(id).await.len(), 1);
    base.env.advance(Duration::SECOND);
    gather_due(&base).await;
    assert_eq!(base.versions(id).await.len(), 2);

    let pause = Duration::seconds(20);
    let times = LONGEST.whole_seconds() / pause.whole_seconds();
    for time in 0..times {
        let (old, new) = (format!("is {time} euro"), format!("is {} euro", time + 1));
        kept(&base, bob.types(&old, &new)).await;
        gather_due(&base).await;
        assert_eq!(base.versions(id).await.len(), 2, "{time}");
        base.env.advance(pause);
    }
    gather_due(&base).await;
    assert_eq!(base.versions(id).await.len(), 3);
    assert_eq!(base.text(id).await, SPEC.replace("ten", &times.to_string()));
}

#[tokio::test]
async fn what_was_written_and_taken_back_makes_no_version() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", SPEC).await;
    let bob = Program::open(&base, base.bob(), id, 2).await;
    kept(&base, bob.types("ten", "twelve")).await;
    kept(&base, bob.types("twelve", "ten")).await;
    base.env.advance(QUIET);
    gather_due(&base).await;
    assert_eq!(base.versions(id).await.len(), 1);
    assert_eq!(opened(&base, id).await.edits, []);

    // What is written next stands on what was taken back.
    kept(&base, bob.types("ten", "six")).await;
    assert_eq!(live_text(&base, id).await, SPEC.replace("ten", "six"));
}

#[tokio::test]
async fn a_damaged_document_keeps_no_other_from_becoming_a_version() {
    let base = Base::new().await;
    let damaged = base.begin("Bad.md", SPEC).await;
    let id = base.begin("Fees.md", SPEC).await;
    for document in [damaged, id] {
        let bob = Program::open(&base, base.bob(), document, 2).await;
        let mut typed = bob.types("ten", "twelve");
        if document == damaged {
            typed.change = vec![9, 9, 9];
        }
        kept(&base, typed).await;
    }
    base.env.advance(QUIET);
    gather_due(&base).await;
    assert_eq!(base.versions(damaged).await.len(), 1);
    assert_eq!(base.versions(id).await.len(), 2);
}

#[tokio::test]
async fn a_text_that_has_become_too_long_to_be_sent_is_a_version_still() {
    let base = Base::new().await;
    let long = format!("End{}", "x".repeat(1024 * 1024 - 3));
    let id = base.begin("Long.md", &long).await;
    let bob = Program::open(&base, base.bob(), id, 2).await;
    kept(&base, bob.types("End", "Beginning")).await;
    base.env.advance(QUIET);
    gather_due(&base).await;
    assert_eq!(base.text(id).await.len(), long.len() + 6);
}

#[tokio::test]
async fn whoever_reads_a_document_reads_what_was_written_live_when_it_can_be_stored() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", SPEC).await;
    let bob = Program::open(&base, base.bob(), id, 2).await;
    let read = ReadDocuments::new(&base.env.deps);
    let first = base.document(id).await.head;
    kept(&base, bob.types("ten", "twelve")).await;
    let asked = read.facts(base.alice(), &at("Fees.md"), Some(first)).await;
    assert_eq!(asked.unwrap().at.document.head, first);
    let paragraphs = read.paragraphs(base.alice(), &at("Fees.md"), 1).await;
    let second = paragraphs.unwrap().document.head;
    assert_ne!(second, first);
    kept(&base, bob.types("twelve", "six")).await;
    let version = read.version(base.alice(), &at("Fees.md"), None).await;
    let third = version.unwrap();
    let content = read.content(base.alice(), &third).await.unwrap();
    assert_eq!(content, SPEC.replace("ten", "six").into_bytes());
    kept(&base, bob.types("six", "one")).await;
    let facts = read.facts(base.alice(), &at("Fees.md"), None).await;
    let fourth = facts.unwrap().at.document.head;
    assert_ne!(fourth, third.id);

    kept(&base, bob.types("one", "two")).await;
    base.env.move_away(None).await;
    let version = read.version(base.alice(), &at("Fees.md"), None).await;
    assert_eq!(version.unwrap().id, fourth);
}

#[tokio::test]
async fn a_link_written_live_gets_the_new_name_before_another_document_takes_the_old_one() {
    for comes_back in [false, true] {
        let base = Base::new().await;
        let other = base.begin("Other.md", "Another\n").await;
        let moved = base.begin("Fees.md", SPEC).await;
        let id = base.begin("List.md", "See this.\n").await;
        let charges = base.put_at(base.alice(), moved, "Charges.md").await;
        charges.unwrap();
        base.rewrite_links().await;
        let bob = Program::open(&base, base.bob(), id, 2).await;
        kept(&base, bob.types("this", "[[Fees]]")).await;

        if comes_back {
            let removed = base.remove(other).await;
            let input = RestoreDocumentInput {
                document: DocumentAt::Id(other),
                from: removed.version,
                version: None,
                to: Some(path("Fees.md")),
                run: None,
            };
            let restore = RestoreDocument::new(&base.env.deps);
            restore.execute(base.alice(), input).await.unwrap();
        } else {
            base.begin("Fees.md", "Another\n").await;
        }

        assert_eq!(base.text(id).await, "See [[Charges]].\n");
    }
}

#[tokio::test]
async fn no_new_name_is_left_of_a_link_that_was_just_deleted_live() {
    let base = Base::new().await;
    let moved = base.begin("Fees.md", SPEC).await;
    let id = base
        .begin("List.md", "One.\n\nSee [[Fees]].\n\n[[Fees]]\n")
        .await;
    base.put_at(base.alice(), moved, "Charges.md")
        .await
        .unwrap();
    let bob = Program::open(&base, base.bob(), id, 2).await;
    kept(&base, bob.types("See [[Fees]].\n\n", "")).await;

    base.rewrite_links().await;

    assert_eq!(live_text(&base, id).await, "One.\n\n[[Charges]]\n");
}

#[tokio::test]
async fn whoever_writes_over_an_older_version_loses_nothing_that_was_written_live() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", SPEC).await;
    let from = base.document(id).await.head;
    let bob = Program::open(&base, base.bob(), id, 2).await;
    kept(&base, bob.types("Friday", "Monday")).await;
    let sent = SPEC.replace("ten", "twelve");
    let write = WriteDocument::new(&base.env.deps);
    let input = base.input("Fees.md", Some(from));

    let done = write.execute(base.alice(), input, sent.into_bytes()).await;

    assert_eq!(done.unwrap().conflicts, []);
    let both = SPEC.replace("ten", "twelve").replace("Friday", "Monday");
    assert_eq!(base.text(id).await, both);
}

#[tokio::test]
async fn no_edition_is_taken_in_place_of_what_was_just_written_there() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", SPEC).await;
    let from = Some(base.document(id).await.head);
    let [hers, his] = ["twelve", "six"].map(|fee| SPEC.replace("ten", fee));
    let hers = base.write(base.alice(), "Fees.md", from, hers).await;
    hers.unwrap();
    let his = base.write(base.bob(), "Fees.md", from, his).await.unwrap();
    let program = Program::open(&base, base.alice(), id, 2).await;
    kept(&base, program.types("twelve", "one")).await;
    let input = SettleConflictInput {
        conflict: his.conflicts[0].id,
        end: ConflictEnd::Taken,
        run: None,
    };

    let settle = SettleDocumentConflict::new(&base.env.deps);
    let taken = settle.execute(base.alice(), input).await;

    assert_eq!(refusal(taken), DocumentRefused::PlaceChanged);
    assert_eq!(base.text(id).await, SPEC.replace("ten", "one"));
}

#[tokio::test]
async fn a_joint_text_is_begun_anew_once_something_of_the_document_is_erased() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", SPEC).await;
    let secret = base.document(id).await.head;
    let bob = Program::open(&base, base.bob(), id, 2).await;
    kept(&base, bob.types("ten", "six")).await;
    base.env.advance(QUIET);
    gather_due(&base).await;
    kept(&base, bob.types("euro", "dollars")).await;

    base.erase(id, secret).await;

    let project = base.env.project;
    let mut tx = base.env.deps.store.read().await.unwrap();
    assert_eq!(tx.live_mark(project, id).await.unwrap(), None);
    drop(tx);
    let text = SPEC.replace("ten euro", "six dollars");
    assert_eq!(base.text(id).await, text);
    let late = bob.types("Friday", "Monday");
    let anew = [Err(LiveRefused::BegunAnew)];
    assert_eq!(keep(&base, vec![late.clone()]).await, anew);
    assert_eq!(live_text(&base, id).await, text);
    assert_eq!(keep(&base, vec![late]).await, anew);
    assert_eq!(live_text(&base, id).await, text);
}

#[tokio::test]
async fn erasing_something_frees_a_document_whose_joint_text_is_damaged() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", "Old\n").await;
    let first = base.document(id).await.head;
    base.overwrite(base.alice(), "Fees.md", id, SPEC).await;
    let bob = Program::open(&base, base.bob(), id, 2).await;
    let damaged = LiveWriting {
        change: vec![9, 9, 9],
        ..bob.types("ten", "six")
    };
    kept(&base, damaged).await;
    let write = WriteDocument::new(&base.env.deps);
    let input = base.input("Fees.md", Some(base.document(id).await.head));
    let blocked = write.execute(base.alice(), input, b"New\n".to_vec()).await;
    assert!(matches!(blocked, Err(AppError::Store(_))), "{blocked:?}");

    base.erase(id, first).await;

    assert_eq!(live_text(&base, id).await, SPEC);
}

#[tokio::test]
async fn an_admin_frees_a_document_whose_only_version_has_a_damaged_joint_text() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", SPEC).await;
    damage(&base, id).await;
    let input = EraseDocumentTextsInput {
        document: DocumentAt::Id(id),
        versions: BTreeSet::new(),
    };
    let erase = EraseDocumentTexts::new(&base.env.deps);
    let done = erase.execute(base.alice(), input).await.unwrap();

    assert_eq!(done, ErasedTexts::default());
    assert_eq!(live_text(&base, id).await, SPEC);
}

async fn damage(base: &Base, id: DocumentId) {
    let bob = Program::open(base, base.bob(), id, 2).await;
    let typed = bob.types("e", "a");
    let damaged = LiveWriting {
        change: vec![9, 9, 9],
        ..typed
    };
    kept(base, damaged).await;
}

#[tokio::test]
async fn a_damaged_note_keeps_no_other_from_getting_the_new_name_in_its_links() {
    let base = Base::new().await;
    let moved = base.begin("Fees.md", SPEC).await;
    let damaged = base.begin("Bad.md", "See [[Fees]].\n").await;
    let id = base.begin("List.md", "[[Fees]]\n").await;
    let charges = base.put_at(base.alice(), moved, "Charges.md").await;
    charges.unwrap();
    damage(&base, damaged).await;

    base.rewrite_links().await;

    assert_eq!(base.text(id).await, "[[Charges]]\n");
}

#[tokio::test]
async fn whoever_was_away_shortens_a_text_that_is_longer_than_one_that_is_sent() {
    let base = Base::new().await;
    let id = base.begin("Long.md", "One\n\nTwo\n\nEnd\n").await;
    let bob = Program::open(&base, base.bob(), id, 2).await;
    kept(&base, bob.types("End", &"x".repeat(1024 * 1024))).await;
    let long = bob.text.text().unwrap();
    let shorter = long.replace("Two\n\n", "");
    let input = RejoinDocumentInput {
        document: DocumentAt::Id(id),
        from: MadeFrom::Text(long),
        key: base.new_key(),
        accepts_loss: false,
        run: None,
    };
    let rejoin = RejoinDocument::new(&base.env.deps);
    let done = rejoin.execute(base.bob(), input, shorter.clone()).await;
    assert!(done.unwrap().conflicts.is_empty());
    assert_eq!(base.text(id).await, shorter);
}

#[tokio::test]
async fn a_joint_text_that_has_grown_too_long_is_begun_anew_once_all_of_it_is_in_a_version() {
    let base = Base::new().await;
    let id = base.begin("Fees.md", SPEC).await;
    let bob = Program::open(&base, base.bob(), id, 2).await;
    kept(&base, bob.types("ten", "twelve")).await;
    let write = WriteLive::new(&base.env.deps);
    let project = base.env.project;
    let renew = async || write.desk.renew(project, id, |_| 0).await.unwrap();

    renew().await;
    assert_eq!(opened(&base, id).await.state.mark.lineage, bob.lineage);

    write.desk.gather(project, id).await.unwrap();
    renew().await;
    let text = SPEC.replace("ten", "twelve");
    assert_eq!(live_text(&base, id).await, text);
    let late = keep(&base, vec![bob.types("twelve", "six")]).await;
    assert_eq!(late, [Err(LiveRefused::BegunAnew)]);
    let anew = Program::open(&base, base.bob(), id, 3).await;
    kept(&base, anew.types("twelve", "six")).await;
    assert_eq!(live_text(&base, id).await, SPEC.replace("ten", "six"));
    assert_eq!(base.versions(id).await.len(), 2);
}
