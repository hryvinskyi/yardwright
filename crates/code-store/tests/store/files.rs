//! The file that a store is kept in.

use yw_code_model::reader::{GraphReader, ReadError};
use yw_code_store::{Pruned, Purpose, Reader, Store, StoreError, ViewName};

use crate::support::{Checkout, Kept, Reading, path, places, revision, view, working};

#[cfg(unix)]
#[test]
fn only_its_owner_can_read_the_store_and_it_is_never_written_through_a_link() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    let own = directory.path().join("code/one");
    let file = own.join("graph.sqlite3");
    let store = Store::open(&file, Purpose::Machine).unwrap();
    store
        .synchronise(
            &working(),
            None,
            &Checkout::of(&[("src/a.rs", "fn send")]),
            &Reading::default(),
        )
        .unwrap();
    let mode = |path: &std::path::Path| path.metadata().unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&own), 0o700);
    let reader = store.reader(&working()).unwrap();
    for entry in std::fs::read_dir(&own).unwrap() {
        let entry = entry.unwrap().path();
        assert_eq!(mode(&entry), 0o600, "{}", entry.display());
    }
    drop(reader);

    let link = directory.path().join("link.sqlite3");
    std::os::unix::fs::symlink(&file, &link).unwrap();
    let refused = Store::open(&link, Purpose::Machine);
    assert!(matches!(refused, Err(StoreError::Link)), "{refused:?}");
}

#[test]
fn a_store_in_memory_holds_its_views_for_itself() {
    let one = Store::in_memory().unwrap();
    let other = Store::in_memory().unwrap();
    let checkout = Checkout::of(&[("src/a.rs", "fn send")]);
    one.synchronise(&working(), None, &checkout, &Reading::default())
        .unwrap();
    let reader = one.reader(&working()).unwrap();
    assert_eq!(places(&reader, "send"), ["src/a.rs#send"]);
    assert!(matches!(other.reader(&working()), Err(StoreError::NoView)));
}

#[test]
fn pruning_deletes_the_other_views_and_gives_their_space_back() {
    let kept = Kept::new();
    let small = Checkout::of(&[("src/a.rs", "fn send")]);
    let mut large = Checkout::of(&[("src/a.rs", "fn send")]);
    for file in 0..40 {
        let text: String = (0..60)
            .map(|line| format!("fn name_{file}_{line}\n"))
            .collect();
        large.write(&format!("src/f{file}.rs"), &text);
    }
    let commit = view("local", ViewName::Revision(revision('b')));
    for (key, checkout) in [(&working(), &small), (&commit, &large)] {
        kept.store
            .synchronise(key, None, checkout, &Reading::default())
            .unwrap();
    }
    let before = kept.store.status(&working()).unwrap().unwrap().bytes;

    let pruned = kept.store.prune(&[working()]).unwrap();

    assert_eq!(
        pruned,
        Pruned {
            views: 1,
            facts: 40
        }
    );
    assert!(matches!(
        kept.store.reader(&commit),
        Err(StoreError::NoView)
    ));
    let after = kept.store.status(&working()).unwrap().unwrap().bytes;
    assert!(after * 2 < before, "{before} bytes became {after}");
    assert!(kept.file().metadata().unwrap().len() * 2 < before);
    let reader = kept.store.reader(&working()).unwrap();
    assert_eq!(places(&reader, "send"), ["src/a.rs#send"]);
    assert!(reader.file(&path("src/f1.rs")).unwrap().is_none());
}

#[test]
fn pruning_does_not_wait_for_a_reader() {
    let kept = Kept::new();
    let checkout = Checkout::of(&[("src/a.rs", "fn send")]);
    kept.store
        .synchronise(&working(), None, &checkout, &Reading::default())
        .unwrap();
    let reader = kept.store.reader(&working()).unwrap();
    let begin = std::time::Instant::now();
    assert_eq!(kept.store.prune(&[]).unwrap().views, 1);
    // A writer would be waited for three times as long.
    assert!(begin.elapsed() < std::time::Duration::from_secs(10));
    assert_eq!(places(&reader, "send"), ["src/a.rs#send"]);
}

#[test]
fn what_neighbours_repeat_takes_little_space() {
    let kept = Kept::new();
    let mut checkout = Checkout::default();
    let calls = "call shop::storage::Shelf::open\ncall Store.send\n".repeat(250);
    for file in 0..40 {
        // Another line each, so that no file has the facts of another one.
        let text = format!("fn f{file}\n{calls}");
        checkout.write(&format!("src/f{file}.rs"), &text);
    }
    kept.store
        .synchronise(&working(), None, &checkout, &Reading::default())
        .unwrap();
    let status = kept.store.status(&working()).unwrap().unwrap();
    let each = status.bytes / (40 * 500);
    assert!(each < 100, "a reference takes {each} bytes");
}

#[test]
fn what_cannot_be_understood_is_called_damaged_so_that_it_can_be_built_anew() {
    let checkout = Checkout::of(&[("src/a.rs", "use mail::queue\nfn send\ncall open")]);
    let facts = |reader: &Reader| {
        let file = reader.file(&path("src/a.rs")).unwrap().unwrap().file.id;
        reader.facts(file).map(|_| ())
    };
    type Read = fn(&Reader) -> Result<(), ReadError>;
    let declarations: Read = |reader| reader.declarations_named("send", 1).map(|_| ());
    let references: Read = |reader| reader.references_named("open", None, 9).map(|_| ());
    let imports: Read = |reader| reader.imports_from("mail", 9).map(|_| ());
    for (damage, read) in [
        (
            "UPDATE declarations SET declaration = x'0102'",
            declarations,
        ),
        ("UPDATE imports SET import = x'0102'", imports),
        ("UPDATE refs SET rows = x'0102'", references),
        // A name leads to references that are nowhere.
        ("DELETE FROM refs", references),
        ("UPDATE uses SET locals = x'80'", references),
        ("UPDATE facts SET text = x'0102'", facts),
        // The text is one of facts, but not of these.
        ("UPDATE facts SET digest = randomblob(32)", facts),
    ] {
        let kept = Kept::new();
        kept.store
            .synchronise(&working(), None, &checkout, &Reading::default())
            .unwrap();
        read(&kept.store.reader(&working()).unwrap()).unwrap();
        kept.database().execute(damage, []).unwrap();
        let read = read(&kept.store.reader(&working()).unwrap());
        assert!(
            matches!(read, Err(ReadError::Damaged(_))),
            "{damage}: {read:?}"
        );
    }

    let directory = tempfile::tempdir().unwrap();
    let other = directory.path().join("other.sqlite3");
    std::fs::write(
        &other,
        "no database at all, and long enough to have a header".repeat(9),
    )
    .unwrap();
    let opened = Store::open(&other, Purpose::Machine);
    assert!(matches!(opened, Err(StoreError::Damaged(_))), "{opened:?}");
}
