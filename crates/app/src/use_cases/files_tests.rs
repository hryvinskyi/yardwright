//! Files attached to an item, read by the project and removed again.

use time::Duration;

use yw_domain::event::{EventKind, HandledFile};
use yw_domain::ids::{FileId, ItemId};
use yw_domain::item::{FileName, FilePlace, FileRefused, NoteFiles, NoteText, SendingKey};

use super::testing::Env;
use super::*;
use crate::actor::Actor;
use crate::error::{AppError, Missing};
use crate::named::NamedFile;

/// An item, and the use cases of a server whose projects hold 100 bytes of files.
struct Scene {
    env: Env,
    app: UseCases,
    item: ItemId,
}

fn sent(item: ItemId, name: &str) -> AttachFileInput {
    AttachFileInput {
        item,
        name: FileName::parse(name).unwrap(),
        key: SendingKey::parse(&name.replace('.', "-")).unwrap(),
        draft: false,
    }
}

impl Scene {
    async fn new() -> Self {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#42").await;
        let app = UseCases::new(&Dependencies {
            files_limit: 100,
            ..env.deps.clone()
        });
        Self { env, app, item }
    }

    async fn attach(&self, who: &Actor, name: &str, content: &str) -> Result<FileMade, AppError> {
        let input = sent(self.item, name);
        let attach = &self.app.attach_file;
        attach
            .execute(who, input, content.as_bytes().to_vec())
            .await
    }

    /// Bob keeps a draft of this name.
    async fn draft(&self, name: &str) -> FileId {
        self.draft_of(&self.env.bob.actor, name).await
    }

    async fn draft_of(&self, who: &Actor, name: &str) -> FileId {
        let input = AttachFileInput {
            draft: true,
            ..sent(self.item, name)
        };
        let made = self.app.attach_file.execute(who, input, b"draft".to_vec());
        made.await.unwrap().file.file.id
    }

    /// Bob writes a note on the item with these files.
    async fn comment(&self, text: &str, files: &[FileId]) -> Result<NoteMade, AppError> {
        let input = AddNoteInput {
            item: self.item,
            text: NoteText::parse(text).unwrap(),
            publish: false,
            source_key: None,
            files: NoteFiles::of(files.iter().copied())?,
        };
        self.app.add_note.execute(&self.env.bob.actor, input).await
    }

    /// The notes of the item as `who` reads them, newest first: what each says and the names of its
    /// files.
    async fn comments(&self, who: &Actor) -> Vec<(String, Vec<String>)> {
        let asked = ItemContextInput {
            item: self.item,
            notes_budget: 10_000,
        };
        let read = self.app.item_context.execute(who, asked).await.unwrap();
        let names = |files: &[NamedFile]| files.iter().map(|f| f.file.name.to_string()).collect();
        read.notes
            .iter()
            .map(|named| (named.note.text.to_string(), names(&named.files)))
            .collect()
    }

    /// The names of the files `who` finds on the item.
    async fn listed(&self, who: &Actor) -> Vec<String> {
        let files = self.app.list_files.execute(who, self.item).await.unwrap();
        let files = files.files.iter();
        files.map(|named| named.file.name.to_string()).collect()
    }

    /// What the project's log says after its first `skip` events.
    async fn told(&self, skip: usize) -> Vec<EventKind> {
        self.env.kinds_after(skip).await
    }
}

fn refused(answer: Result<impl std::fmt::Debug, AppError>) -> FileRefused {
    match answer {
        Err(AppError::File(refused)) => refused,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_file_a_person_attaches_is_read_by_everyone_and_told_to_who_follows() {
    let scene = Scene::new().await;
    let (alice, bob) = (&scene.env.alice.actor, &scene.env.bob.actor);
    let before = scene.env.events().await.len();
    let made = scene.attach(bob, "log.txt", "all well").await.unwrap();
    let file = &made.file.file;
    assert_eq!((made.file.by.as_str(), made.existing), ("bob", false));
    assert_eq!((file.kind.as_str(), file.size), ("text", 8));

    for reader in [alice, bob, &scene.env.importer] {
        assert_eq!(scene.listed(reader).await, ["log.txt"]);
        let open = &scene.app.open_file;
        assert_eq!(open.find(reader, scene.item, file.id).await.unwrap(), *file);
        let content = open.execute(reader, scene.item, file.id).await.unwrap();
        assert_eq!(content, b"all well");
    }
    let attached = EventKind::FileAttached(HandledFile {
        item: scene.item,
        file: file.id,
        by: bob.member,
        name: file.name.clone(),
    });
    assert_eq!(scene.told(before).await, [attached]);
    let asked = ItemContextInput {
        item: scene.item,
        notes_budget: 0,
    };
    let read = scene.app.item_context.execute(bob, asked).await.unwrap();
    assert!(read.following, "whoever attaches a file follows the item");
    assert_eq!(read.files, std::slice::from_ref(&made.file));
    let listed = scene.app.list_files.execute(bob, scene.item).await.unwrap();
    assert_eq!(listed.files, read.files);
    assert_eq!(listed.digest, read.digest().unwrap());

    let importer = scene.attach(&scene.env.importer, "b.txt", "b").await;
    assert!(matches!(importer, Err(AppError::Forbidden)));
    let elsewhere = scene.app.open_file.find(bob, ItemId(999), file.id).await;
    assert!(matches!(
        elsewhere,
        Err(AppError::NotFound(Missing::File(_)))
    ));
}

#[tokio::test]
async fn a_file_there_is_no_room_for_is_refused_before_it_is_read_and_when_it_is_stored() {
    let scene = Scene::new().await;
    let bob = &scene.env.bob.actor;
    scene.attach(bob, "a.txt", &"a".repeat(60)).await.unwrap();
    let draft = scene.draft("draft.txt").await;
    let full = FileRefused::Full {
        limit: 100,
        used: 65,
    };
    let input = sent(scene.item, "b.txt");
    let announce = |size| scene.app.attach_file.announce(bob, &input, size);
    assert_eq!(refused(announce(Some(36)).await), full);
    assert_eq!(announce(Some(35)).await.unwrap(), None);
    assert_eq!(announce(None).await.unwrap(), None);
    let stored = scene.attach(bob, "b.txt", &"b".repeat(36)).await;
    assert_eq!(refused(stored), full);
    assert_eq!(scene.listed(bob).await, ["a.txt"]);

    let removed = scene.app.remove_file.execute(bob, scene.item, draft).await;
    assert!(removed.unwrap());
    scene.attach(bob, "b.txt", &"b".repeat(36)).await.unwrap();
}

#[tokio::test]
async fn the_most_files_are_counted_on_the_item_itself_and_among_ones_own_drafts() {
    let scene = Scene::new().await;
    let (alice, bob) = (&scene.env.alice.actor, &scene.env.bob.actor);
    let note = AddNoteInput {
        item: scene.item,
        text: NoteText::parse("Seen.").unwrap(),
        publish: false,
        source_key: None,
        files: NoteFiles::default(),
    };
    let note = scene.app.add_note.execute(bob, note).await.unwrap().note.id;
    let first = scene.attach(bob, "a.txt", "a").await.unwrap().file.file;
    let mut tx = scene.env.deps.store.begin().await.unwrap();
    let mut id = 1_000_000;
    for (place, count) in [
        (FilePlace::Item, 48),
        (FilePlace::Note(note), 9),
        (FilePlace::Draft, 20),
    ] {
        for _ in 0..count {
            id += 1;
            let mut file = first.clone();
            (file.id, file.place) = (FileId(id), place);
            let key = SendingKey::parse(&format!("more-{id}")).unwrap();
            tx.insert_file(scene.env.project, &file, &key, Vec::new())
                .await
                .unwrap();
        }
    }
    tx.commit().await.unwrap();
    let roomy = AttachFile::new(&scene.env.deps);
    let send = |who, name: &str, draft| {
        let input = AttachFileInput {
            draft,
            ..sent(scene.item, name)
        };
        roomy.execute(who, input, b"x".to_vec())
    };
    send(alice, "the-fiftieth.txt", false).await.unwrap();
    let more = refused(send(alice, "one-more.txt", false).await);
    assert_eq!(more, FileRefused::TooMany { limit: 50 });
    let more = refused(send(bob, "bobs.txt", true).await);
    assert_eq!(more, FileRefused::TooMany { limit: 20 });
    send(alice, "hers.txt", true).await.unwrap();
}

#[tokio::test]
async fn a_file_sent_again_under_its_key_is_the_one_already_stored() {
    let scene = Scene::new().await;
    let (alice, bob) = (&scene.env.alice.actor, &scene.env.bob.actor);
    let all = "a".repeat(100);
    let other = scene.env.item("gh:acme/widgets#43").await;
    let made = scene.attach(bob, "a.txt", &all).await.unwrap();
    let before = scene.env.events().await.len();

    let input = sent(scene.item, "a.txt");
    let announced = scene.app.attach_file.announce(bob, &input, Some(100)).await;
    assert_eq!(announced.unwrap(), Some(made.file.clone()));
    let again = scene.attach(bob, "a.txt", &all).await.unwrap();
    assert_eq!((again.file, again.existing), (made.file, true));
    assert_eq!(scene.listed(bob).await, ["a.txt"]);
    assert_eq!(scene.told(before).await, []);

    let as_draft = AttachFileInput {
        draft: true,
        ..input.clone()
    };
    for (case, asked, size) in [
        ("another name", sent(scene.item, "b.txt"), 100),
        ("another item", sent(other, "a.txt"), 100),
        ("another size", input.clone(), 99),
        ("a draft", as_draft, 100),
    ] {
        let asked = AttachFileInput {
            key: input.key.clone(),
            ..asked
        };
        let attach = &scene.app.attach_file;
        let answer = attach.execute(bob, asked, vec![b'a'; size]).await;
        assert_eq!(refused(answer), FileRefused::KeyTaken, "{case}");
    }
    let hers = refused(scene.attach(alice, "a.txt", &all).await);
    assert!(
        matches!(hers, FileRefused::Full { .. }),
        "a key is its sender's own: {hers:?}"
    );
}

#[tokio::test]
async fn a_file_is_removed_once_by_who_may_and_the_log_keeps_its_name() {
    let scene = Scene::new().await;
    let (alice, bob) = (&scene.env.alice.actor, &scene.env.bob.actor);
    let remove = &scene.app.remove_file;
    let hers = scene
        .attach(alice, "hers.txt", "h")
        .await
        .unwrap()
        .file
        .file;
    let his = scene.attach(bob, "his.txt", "h").await.unwrap().file.file;
    let other = scene.env.item("gh:acme/widgets#43").await;
    let before = scene.env.events().await.len();

    let answer = remove.execute(bob, scene.item, hers.id).await;
    assert_eq!(refused(answer), FileRefused::NotYours);
    let answer = remove
        .execute(&scene.env.importer, scene.item, his.id)
        .await;
    assert!(matches!(answer, Err(AppError::Forbidden)));
    let answer = remove.execute(bob, other, his.id).await;
    assert!(matches!(answer, Err(AppError::NotFound(Missing::File(_)))));
    assert_eq!(scene.told(before).await, []);

    assert!(remove.execute(alice, scene.item, his.id).await.unwrap());
    assert!(!remove.execute(alice, scene.item, his.id).await.unwrap());
    let removed = EventKind::FileRemoved(HandledFile {
        item: scene.item,
        file: his.id,
        by: alice.member,
        name: his.name,
    });
    assert_eq!(scene.told(before).await, [removed]);
    assert_eq!(scene.listed(bob).await, ["hers.txt"]);
    let gone = scene.app.open_file.execute(bob, scene.item, his.id).await;
    assert!(matches!(gone, Err(AppError::NotFound(Missing::File(_)))));
}

#[tokio::test]
async fn a_draft_is_its_authors_alone_and_no_event_tells_of_it() {
    let scene = Scene::new().await;
    let (alice, bob) = (&scene.env.alice.actor, &scene.env.bob.actor);
    let before = scene.env.events().await.len();
    let draft = scene.draft("draft.txt").await;
    let (open, remove) = (&scene.app.open_file, &scene.app.remove_file);

    assert_eq!(scene.listed(bob).await, [""; 0]);
    let read = open.execute(bob, scene.item, draft).await;
    assert_eq!(read.unwrap(), b"draft");
    let read = open.execute(alice, scene.item, draft).await;
    assert!(matches!(read, Err(AppError::NotFound(Missing::File(_)))));
    assert!(!remove.execute(alice, scene.item, draft).await.unwrap());
    assert!(remove.execute(bob, scene.item, draft).await.unwrap());
    assert_eq!(scene.told(before).await, []);
}

#[tokio::test]
async fn a_project_that_moved_away_has_its_files_read_and_takes_no_more() {
    let scene = Scene::new().await;
    let bob = &scene.env.bob.actor;
    let file = scene.attach(bob, "a.txt", "a").await.unwrap().file.file;
    scene.env.move_away(None).await;
    let input = sent(scene.item, "b.txt");
    let announced = scene.app.attach_file.announce(bob, &input, Some(1)).await;
    assert!(announced.unwrap_err().takes_no_changes());
    let attached = scene.attach(bob, "b.txt", "b").await;
    assert!(attached.unwrap_err().takes_no_changes());
    let read = scene.app.open_file.execute(bob, scene.item, file.id).await;
    assert_eq!(read.unwrap(), b"a");
}

/// A comment as [`Scene::comments`] tells of it.
fn comment(text: &str, files: &[&str]) -> (String, Vec<String>) {
    let files = files.iter().map(|name| (*name).to_owned()).collect();
    (text.to_owned(), files)
}

#[tokio::test]
async fn a_comment_appears_with_its_files_and_takes_them_with_it_when_deleted() {
    let scene = Scene::new().await;
    let (alice, bob) = (&scene.env.alice.actor, &scene.env.bob.actor);
    let files = [scene.draft("a.txt").await, scene.draft("b.txt").await];
    assert_eq!(scene.listed(alice).await, [""; 0]);
    let before = scene.env.events().await.len();
    let made = scene.comment("Both logs.", &files).await.unwrap();

    let whole = comment("Both logs.", &["a.txt", "b.txt"]);
    assert_eq!(scene.comments(alice).await, [whole]);
    assert_eq!(scene.listed(alice).await, ["a.txt", "b.txt"]);
    let told = scene.told(before).await;
    assert!(
        matches!(told[..], [EventKind::NoteAdded(_)]),
        "the comment is told of, not each file: {told:?}"
    );

    let removed = scene.app.remove_note.execute(bob, scene.item, made.note.id);
    assert!(removed.await.unwrap());
    assert_eq!(scene.listed(bob).await, [""; 0]);
    let gone = scene.app.open_file.execute(bob, scene.item, files[0]).await;
    assert!(matches!(gone, Err(AppError::NotFound(Missing::File(_)))));
}

#[tokio::test]
async fn a_comment_is_not_written_with_a_file_that_does_not_wait_for_it() {
    let scene = Scene::new().await;
    let (alice, bob) = (&scene.env.alice.actor, &scene.env.bob.actor);
    let mine = scene.draft("mine.txt").await;
    let sent_already = scene.draft("sent.txt").await;
    scene.comment("First.", &[sent_already]).await.unwrap();
    let own = scene.attach(bob, "own.txt", "o").await.unwrap();
    let elsewhere = AttachFileInput {
        draft: true,
        ..sent(scene.env.item("gh:acme/widgets#43").await, "elsewhere.txt")
    };
    let attach = &scene.app.attach_file;
    let elsewhere = attach.execute(bob, elsewhere, b"e".to_vec()).await.unwrap();

    for (case, file) in [
        ("another member's", scene.draft_of(alice, "hers.txt").await),
        ("one of another comment", sent_already),
        ("one of the item itself", own.file.file.id),
        ("one of another item", elsewhere.file.file.id),
        ("one that never was", FileId(999)),
    ] {
        let answer = scene.comment("Second.", &[mine, file]).await;
        let files = vec![file];
        assert_eq!(refused(answer), FileRefused::Gone { files }, "{case}");
    }
    assert_eq!(
        scene.comments(bob).await,
        [comment("First.", &["sent.txt"])]
    );
    scene.comment("Second.", &[mine]).await.unwrap();
}

#[tokio::test]
async fn a_draft_is_taken_back_until_a_comment_has_it() {
    let scene = Scene::new().await;
    let bob = &scene.env.bob.actor;
    let own = scene.attach(bob, "own.txt", "o").await.unwrap();
    let noted = scene.draft("noted.txt").await;
    scene.comment("Seen.", &[noted]).await.unwrap();
    let waits = scene.draft("waits.txt").await;
    let hers = scene.draft_of(&scene.env.alice.actor, "hers.txt").await;

    for (case, file, removed) in [
        ("a draft", waits, true),
        ("one that is gone", waits, false),
        ("one of a comment", noted, false),
        ("one of the item itself", own.file.file.id, false),
        ("another member's draft", hers, false),
    ] {
        let remove = &scene.app.remove_file;
        let answer = remove.execute_draft(bob, scene.item, file).await;
        assert_eq!(answer.unwrap(), removed, "{case}");
    }
    assert_eq!(scene.listed(bob).await, ["own.txt", "noted.txt"]);
}

#[tokio::test]
async fn a_file_whose_comment_was_never_sent_goes_after_a_day() {
    let scene = Scene::new().await;
    let bob = &scene.env.bob.actor;
    scene.attach(bob, "own.txt", "o").await.unwrap();
    let sent = scene.draft("sent.txt").await;
    scene.comment("Seen.", &[sent]).await.unwrap();
    let mut old = Vec::new();
    for number in 0..12 {
        old.push(scene.draft(&format!("old-{number}.txt")).await);
    }
    scene.env.advance(Duration::hours(24));
    let young = scene.draft("young.txt").await;
    scene.env.advance(Duration::seconds(1));
    let before = scene.env.events().await.len();
    // The projects are listed in the first transaction.
    scene.env.fakes.store.fail_commit_in(2);
    let report = scene.app.prune.execute().await.unwrap();
    let failed: Vec<_> = report.failed.iter().map(|(project, _)| *project).collect();
    assert_eq!(failed, [scene.env.project]);
    let report = scene.app.prune.execute().await.unwrap();
    assert!(report.failed.is_empty(), "{:?}", report.failed);

    let open = &scene.app.open_file;
    for file in old {
        let gone = open.find(bob, scene.item, file).await;
        assert!(matches!(gone, Err(AppError::NotFound(Missing::File(_)))));
    }
    assert!(open.find(bob, scene.item, young).await.is_ok());
    assert_eq!(scene.listed(bob).await, ["own.txt", "sent.txt"]);
    assert_eq!(scene.told(before).await, [], "nobody else saw them");
}
