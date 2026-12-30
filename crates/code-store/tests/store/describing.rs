//! The vectors by which the definitions of published snapshots are compared.

use std::ops::ControlFlow;

use yw_code_model::digest::Digest;
use yw_code_model::names::RelativePath;
use yw_code_model::publication::{DeclarationVectors, SnapshotRef, VectorSet};
use yw_code_model::reader::SymbolId;

use crate::support::{Archive, Machine, main_branch};

pub const MODEL: &str = "tiny-model@1";

const SET: VectorSet = VectorSet { left_out: 7 };

/// The definitions of a snapshot, each with the digest of its name.
fn definitions(archive: &Archive, snapshot: &SnapshotRef) -> Vec<(SymbolId, Digest)> {
    let reader = archive.open(snapshot).unwrap();
    let mut definitions = Vec::new();
    for row in reader.files(None, 99).unwrap().rows {
        let file = row.file.id;
        for declaration in &reader.facts(file).unwrap().unwrap().declarations {
            let local = declaration.id;
            let digest = Digest::of(declaration.name.as_bytes());
            definitions.push((SymbolId { file, local }, digest));
        }
    }
    definitions
}

/// The numbers that a model makes of a name.
fn numbers(digest: Digest) -> Vec<f32> {
    let bytes = digest.as_bytes().iter().take(2);
    bytes.map(|byte| f32::from(*byte) / -3.0).collect()
}

/// Gives every definition of a snapshot its vector, and says how many vectors had to be made.
pub fn describe(archive: &Archive, snapshot: &SnapshotRef, model: &str) -> usize {
    let definitions = definitions(archive, snapshot);
    let give = |made: &[_]| {
        let store = &archive.store;
        store.describe(snapshot, model, &definitions, made).unwrap()
    };
    let missing = give(&[]);
    let made = missing.iter().map(|digest| (*digest, numbers(*digest)));
    let made: Vec<(Digest, Vec<f32>)> = made.collect();
    assert_eq!(give(&made), []);
    missing.len()
}

pub fn finish(archive: &Archive, snapshot: &SnapshotRef, model: &str) {
    archive.store.finish(snapshot, model, SET).unwrap();
}

/// The files with the numbers of their definitions, as many as are wanted; none without a finished
/// set.
pub fn shown(
    archive: &Archive,
    snapshot: &SnapshotRef,
    model: &str,
    most: usize,
) -> Option<Vec<(String, Vec<f32>)>> {
    let mut shown = Vec::new();
    let mut visitor = |_: SymbolId, path: &RelativePath, numbers: &[f32]| {
        shown.push((path.to_string(), numbers.to_vec()));
        if shown.len() < most {
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(())
        }
    };
    let store = &archive.store;
    let set = store.visit(snapshot, model, &mut visitor).unwrap()?;
    assert_eq!(set, SET);
    Some(shown)
}

#[test]
fn a_vector_is_made_once_for_all_snapshots_of_a_repository() {
    let archive = Archive::new();
    let twice = [("src/a.rs", "fn send"), ("src/b.rs", "fn send")];
    archive.publish(&main_branch(), &Machine::at('a', &twice));
    let first = archive.named(&main_branch());
    assert_eq!(describe(&archive, &first, MODEL), 1);
    let more = [("src/a.rs", "fn send"), ("src/c.rs", "fn draw")];
    archive.publish(&main_branch(), &Machine::at('b', &more));
    assert_eq!(describe(&archive, &archive.named(&main_branch()), MODEL), 1);
}

#[test]
fn only_the_finished_set_of_the_same_model_is_shown() {
    let archive = Archive::new();
    let files = [("src/a.rs", "fn send"), ("src/b.rs", "fn draw")];
    archive.publish(&main_branch(), &Machine::at('a', &files));
    let snapshot = archive.named(&main_branch());
    describe(&archive, &snapshot, MODEL);
    assert_eq!(shown(&archive, &snapshot, MODEL, 9), None);
    let set = || archive.store.set(&snapshot, MODEL).unwrap();
    assert_eq!(set(), None);

    finish(&archive, &snapshot, MODEL);
    assert_eq!(set(), Some(SET));
    let of = |name: &str| numbers(Digest::of(name.as_bytes()));
    let mut all = vec![
        ("src/a.rs".to_owned(), of("send")),
        ("src/b.rs".to_owned(), of("draw")),
    ];
    assert_eq!(shown(&archive, &snapshot, MODEL, 9), Some(all.clone()));
    let other = "tiny-model@2";
    assert_eq!(shown(&archive, &snapshot, other, 9), None);
    all.truncate(1);
    assert_eq!(shown(&archive, &snapshot, MODEL, 1), Some(all));

    // Another model begins with a set of its own, and of the one before a part is left at most.
    assert_eq!(describe(&archive, &snapshot, other), 2);
    for model in [MODEL, other] {
        assert_eq!(shown(&archive, &snapshot, model, 9), None, "{model}");
    }
}
