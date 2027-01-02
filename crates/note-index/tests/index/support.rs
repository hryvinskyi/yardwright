//! An index in a directory of its own, and documents to put there.

use std::collections::BTreeSet;
use std::path::PathBuf;

use tempfile::TempDir;
use yw_note_index::{Direction, Facts, Index, Query, Section};

pub const MODEL: &str = "example-model";
pub const SHELF: &str = "widgets";

pub struct Desk {
    directory: TempDir,
    pub index: Index,
}

impl Desk {
    pub fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let (index, _) = Index::open(&directory.path().join("index")).unwrap();
        Self { directory, index }
    }

    pub fn file(&self) -> PathBuf {
        self.directory.path().join("index")
    }

    /// How many openings on a shelf are still to get a vector of the model.
    pub fn without_vector(&self, shelf: &str, model: &str) -> usize {
        let asked = self.index.without_vector(&[shelf.to_owned()], model, 9);
        asked.unwrap().len()
    }

    /// A copy of the file as it stands, with nothing left in a log.
    pub fn copy(&self) -> PathBuf {
        assert!(self.index.purge().unwrap());
        let copy = self.directory.path().join("copy");
        std::fs::copy(self.file(), &copy).unwrap();
        copy
    }

    /// Puts a document on the shelf, each of whose sections consists of these words.
    pub fn put(&self, document: u64, sections: &[&str]) {
        self.put_on(SHELF, &facts(document), sections);
    }

    pub fn put_on(&self, shelf: &str, facts: &Facts, sections: &[&str]) {
        let sections: Vec<Section> = sections
            .iter()
            .zip(0..)
            .map(|(words, nth)| Section {
                place: nth..nth + 1,
                words: (*words).to_owned(),
                opening: (*words).to_owned(),
            })
            .collect();
        self.index
            .put(shelf, facts, &sections, &BTreeSet::new())
            .unwrap();
    }

    /// Gives each opening that has none the vector that `of` says of its words.
    pub fn give_vectors(&self, of: impl Fn(&str) -> Vec<f32>) {
        let openings = self
            .index
            .without_vector(&[SHELF.to_owned()], MODEL, 1000)
            .unwrap();
        let made: Vec<_> = openings
            .into_iter()
            .map(|opening| (opening.clone(), of(&opening.words)))
            .collect();
        self.index.put_vectors(MODEL, &made).unwrap();
    }

    /// The documents that a question finds, the best first.
    pub fn found(&self, query: &Query<'_>) -> Vec<u64> {
        let hits = self.index.search(SHELF, query).unwrap();
        hits.iter().map(|hit| hit.document).collect()
    }
}

pub fn facts(document: u64) -> Facts {
    Facts {
        document,
        path: format!("Notes/{document}.md"),
        label: "living".to_owned(),
        weight: 1.0,
        rules: [1; 32],
        text: [7; 32],
    }
}

pub const fn words(words: &str) -> Query<'_> {
    Query {
        words,
        vector: None,
        label: None,
        within: None,
    }
}

pub const fn alike<'a>(words: &'a str, vector: &'a [f32]) -> Query<'a> {
    Query {
        vector: Some(Direction {
            model: MODEL,
            numbers: vector,
            least: 0.5,
        }),
        ..self::words(words)
    }
}
