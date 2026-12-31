//! What must never be found from somewhere else.

use yw_code_model::facts::FileModule;
use yw_code_model::reader::{GapScope, GraphReader};
use yw_code_store::{Store, ViewKey, ViewName};

use crate::support::{Checkout, Kept, Reading, path, places, revision, view, working};

fn synchronise(store: &Store, key: &ViewKey, checkout: &Checkout) -> u64 {
    store
        .synchronise(key, None, checkout, &Reading::default())
        .unwrap()
        .parsed
}

/// Everything that can be found of the word `secret` or of its file, by every way that does not start
/// with an id.
fn found(reader: &impl GraphReader) -> Vec<String> {
    let mut found = places(reader, "secret");
    let starting = reader.declarations_starting("secr", 9).unwrap().rows;
    found.extend(
        starting
            .iter()
            .map(|row| format!("start {}", row.file.path)),
    );
    let searched = reader.search(&["secret".to_owned()], 9).unwrap();
    found.extend(
        searched
            .iter()
            .map(|(row, _)| format!("search {}", row.file.path)),
    );
    let called = reader.references_named("secret", None, 9).unwrap().rows;
    found.extend(called.iter().map(|row| format!("call {}", row.file.path)));
    let aliases = reader.aliases_of("secret").unwrap();
    found.extend(aliases.iter().map(|row| format!("alias {}", row.file.path)));
    let importers = reader.imports_from("vault", 9).unwrap().rows;
    found.extend(
        importers
            .iter()
            .map(|row| format!("import {}", row.file.path)),
    );
    let subtypes = reader.subtypes_of("Secret").unwrap();
    found.extend(
        subtypes
            .iter()
            .map(|row| format!("subtype {}", row.file.path)),
    );
    let given = reader.implementations_of("Secret").unwrap();
    found.extend(
        given
            .iter()
            .map(|row| format!("implementation {}", row.file.path)),
    );
    let mentions = reader.mentions("secret", 9).unwrap().rows;
    found.extend(mentions.iter().map(|path| format!("mention {path}")));
    let module = FileModule::Tree(vec!["src".into(), "s".into()]);
    let files = reader.files_of(&module).unwrap();
    found.extend(files.iter().map(|row| format!("module {}", row.file.path)));
    let gaps = reader.gaps(GapScope::Everything, 9).unwrap();
    found.extend(
        gaps.iter()
            .filter_map(|gap| Some(format!("gap {}", gap.path.as_ref()?))),
    );
    found
}

const SECRET: &str = "fn secret\ncall secret\nuse vault::secret as key\ntype Key : Secret\nimpl Secret for Key\nword secret\nmacro\n";

#[test]
fn two_projects_with_one_repository_id_know_nothing_of_each_other() {
    let kept = Kept::new();
    let (one, other) = (working(), view("other", ViewName::Working));
    synchronise(&kept.store, &one, &Checkout::of(&[("src/s.rs", SECRET)]));
    synchronise(
        &kept.store,
        &other,
        &Checkout::of(&[("src/o.rs", "fn open")]),
    );

    let own = found(&kept.store.reader(&one).unwrap());
    assert_eq!(own.len(), 12, "{own:?}");
    let reader = kept.store.reader(&other).unwrap();
    assert_eq!(found(&reader), [""; 0]);
    assert_eq!(places(&reader, "open"), ["src/o.rs#open"]);

    // That the other project has parsed the same file is not used either, for it would be told by it.
    let parsed = synchronise(&kept.store, &other, &Checkout::of(&[("src/s.rs", SECRET)]));
    assert_eq!(parsed, 1);
}

#[test]
fn what_one_work_tree_adds_or_deletes_is_so_in_its_own_view_alone() {
    let base = Checkout::of(&[("src/a.rs", "fn send"), ("src/b.rs", "fn carry")]);
    let mut first = Checkout::of(&[("src/a.rs", "fn send\nfn secret")]);
    first.write("src/s.rs", SECRET);
    let mut second = Checkout::of(&[("src/b.rs", "fn carry")]);
    second.write("src/a.rs", "fn send\nfn open");

    let one = Kept::new();
    let two = Kept::new();
    let staged = view("local", ViewName::Staged);
    let commit = view("local", ViewName::Revision(revision('a')));
    for store in [&one.store, &two.store] {
        synchronise(store, &commit, &base);
    }
    // Two trees with a database each, and two views of one database.
    for (ours, theirs, their_view) in [
        (&one.store, &two.store, &working()),
        (&one.store, &one.store, &staged),
    ] {
        synchronise(ours, &working(), &first);
        synchronise(theirs, their_view, &second);
        let ours = ours.reader(&working()).unwrap();
        let theirs = theirs.reader(their_view).unwrap();
        assert_eq!(
            places(&ours, "secret"),
            ["src/a.rs#secret", "src/s.rs#secret"]
        );
        assert_eq!(places(&ours, "carry"), [""; 0]);
        assert_eq!(places(&ours, "open"), [""; 0]);
        assert_eq!(found(&theirs), [""; 0]);
        assert_eq!(places(&theirs, "carry"), ["src/b.rs#carry"]);
        assert_eq!(places(&theirs, "open"), ["src/a.rs#open"]);
    }
    let base = one.store.reader(&commit).unwrap();
    assert_eq!(places(&base, "carry"), ["src/b.rs#carry"]);
    assert_eq!(found(&base), [""; 0]);
    assert!(base.file(&path("src/s.rs")).unwrap().is_none());
}
