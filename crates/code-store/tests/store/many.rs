//! Many files that are read at one time.

use std::sync::Mutex;

use yw_code_model::reader::GraphReader;
use yw_code_store::{Purpose, Store, StoreError, ViewName};

use crate::support::{Checkout, Kept, Reading, path, places, view, working};

/// Files that hold the same declaration each.
fn checkout(files: usize) -> Checkout {
    let mut checkout = Checkout::default();
    for file in 0..files {
        checkout.write(&format!("src/f{file:03}.rs"), "fn send\ncall send\n");
    }
    checkout
}

fn synchronise(store: &Store, checkout: &Checkout, reading: &Reading) -> Result<u64, StoreError> {
    store
        .synchronise(&working(), None, checkout, reading)
        .map(|report| report.parsed)
}

#[test]
fn a_file_that_is_read_last_stands_where_its_path_puts_it() {
    let kept = Kept::new();
    let files = checkout(40);
    let reading = Reading {
        last: Some(("src/f000.rs", "src/f039.rs")),
        ..Reading::default()
    };
    synchronise(&kept.store, &files, &reading).unwrap();

    let reader = kept.store.reader(&working()).unwrap();
    let first: Vec<_> = files.files.keys().take(9).map(|file| path(file)).collect();
    let declared = reader.declarations_named("send", 9).unwrap().rows;
    let referred = reader.references_named("send", None, 9).unwrap().rows;
    let found = reader.search(&["send".to_owned()], 9).unwrap();
    assert!(found.iter().all(|(_, score)| *score == found[0].1));
    for (question, rows) in [
        (
            "declarations",
            declared.into_iter().map(|row| row.file).collect::<Vec<_>>(),
        ),
        (
            "references",
            referred.into_iter().map(|row| row.file).collect(),
        ),
        (
            "search",
            found.into_iter().map(|(row, _)| row.file).collect(),
        ),
    ] {
        let rows: Vec<_> = rows.into_iter().map(|file| file.path.clone()).collect();
        assert_eq!(rows, first, "{question}");
    }
}

#[test]
fn the_first_file_that_fails_ends_the_work_and_leaves_the_view_as_it_was() {
    let kept = Kept::new();
    synchronise(&kept.store, &checkout(1), &Reading::default()).unwrap();
    let files = checkout(200);
    let some = |file: &str| file > "src/f120.rs";
    let every = |_: &str| true;
    for (reading, first) in [
        (
            Reading {
                failing: some,
                ..Reading::default()
            },
            "src/f121.rs",
        ),
        (
            Reading {
                panicking: some,
                ..Reading::default()
            },
            "src/f121.rs",
        ),
        (
            Reading {
                failing: every,
                ..Reading::default()
            },
            "src/f001.rs",
        ),
    ] {
        files.take_read();
        let ended = synchronise(&kept.store, &files, &reading);
        assert!(
            matches!(&ended, Err(StoreError::Extract { path: failed, .. }) if *failed == path(first)),
            "{first}: {ended:?}"
        );
        if first == "src/f001.rs" {
            let read = files.take_read().len();
            assert!(read <= 8, "{read} files were read after all of them failed");
        }
        let reader = kept.store.reader(&working()).unwrap();
        assert_eq!(places(&reader, "send"), ["src/f000.rs#send"]);
    }
    let parsed = synchronise(&kept.store, &files, &Reading::default());
    assert_eq!(parsed.unwrap(), 199, "nothing of the others was kept");
}

#[test]
fn what_somebody_else_writes_while_the_files_are_read_does_not_mix_with_them() {
    let first = Checkout::of(&[("src/a.rs", "fn send"), ("src/b.rs", "fn carry")]);
    let mut second = Checkout::of(&[("src/a.rs", "fn send_all"), ("src/b.rs", "fn carry")]);
    second.touched.insert("src/b.rs".into(), 1);
    type Elsewhere = fn(&Store);
    let writes: Elsewhere = |store| {
        let third = Checkout::of(&[("src/c.rs", "fn draw"), ("src/b.rs", "fn fetch")]);
        synchronise(store, &third, &Reading::default()).unwrap();
    };
    let writes_apart: Elsewhere = |store| {
        let third = Checkout::of(&[("src/a.rs", "fn draw"), ("src/b.rs", "fn fetch")]);
        let other = view("local", ViewName::Staged);
        store
            .synchronise(&other, None, &third, &Reading::default())
            .unwrap();
    };
    let deletes: Elsewhere = |store| {
        store.prune(&[]).unwrap();
    };
    // Only facts that are gone make it necessary to read the files once more.
    for (what, elsewhere, again) in [
        ("the same view", writes, false),
        ("another view", writes_apart, false),
        ("everything goes", deletes, true),
    ] {
        let kept = Kept::new();
        synchronise(&kept.store, &first, &Reading::default()).unwrap();
        // It does not wait for as long as a store on a machine does.
        let other = Store::open(&kept.file(), Purpose::Team).unwrap();
        let reading = Reading {
            meanwhile: Mutex::new(Some(Box::new(move || elsewhere(&other)))),
            ..Reading::default()
        };
        synchronise(&kept.store, &second, &reading).unwrap();
        assert_eq!(second.take_read().len() > 2, again, "{what}");

        let reader = kept.store.reader(&working()).unwrap();
        let declared = reader.declarations_starting("", 9).unwrap().rows;
        let declared: Vec<_> = declared.into_iter().map(|row| row.qualified).collect();
        assert_eq!(declared, ["send_all", "carry"], "{what}");
        assert_eq!(reader.files(None, 9).unwrap().rows.len(), 2, "{what}");
        drop(reader);
        let status = kept.store.status(&working()).unwrap().unwrap();
        assert_eq!(status.version.snapshot, status.inputs.identity());
        assert_eq!(synchronise(&kept.store, &second, &reading).unwrap(), 0);
    }
}
