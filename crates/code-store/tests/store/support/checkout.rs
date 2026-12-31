//! Files that a test holds in its hands.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use yw_code_model::digest::Digest;
use yw_code_model::facts::{FactsVersion, FileFacts, GrammarVersion};
use yw_code_model::gaps::Gap;
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::packages::Package;
use yw_code_model::snapshot::{Layer, SelectionVersion};
use yw_code_store::{
    CoveredFile, ExtractError, Extractor, ListedFile, Listing, SourceError, Versions, ViewSource,
};

use super::{facts_of, path, revision};

/// The files of a view. A file ending in `.py` is Python, one in `.txt` a plain text and every other one
/// Rust.
#[derive(Default)]
pub struct Checkout {
    pub files: BTreeMap<String, String>,
    /// The files that are written in Latin-1 and not in UTF-8.
    pub latin: BTreeSet<String>,
    /// Added to the stamps, so that a file looks changed and is not.
    pub touched: BTreeMap<String, u32>,
    pub packages: Vec<Package>,
    pub gaps: Vec<Gap>,
    pub unread: u64,
    pub selection: u32,
    /// The files that were read since this was last emptied.
    pub read: Mutex<Vec<String>>,
    /// Reading this file finds that it is another one by now.
    pub moving: Option<String>,
    /// The files are others as soon as more than so many were read.
    pub moves_after: Option<usize>,
    /// The digit that the commit is made of; `a` when none is said.
    pub commit: Option<char>,
}

impl Checkout {
    pub fn of(files: &[(&str, &str)]) -> Self {
        let mut checkout = Self::default();
        for (file, text) in files {
            checkout.write(file, text);
        }
        checkout
    }

    pub fn write(&mut self, file: &str, text: &str) {
        self.files.insert(file.to_owned(), text.to_owned());
    }

    /// A file as it is read.
    pub fn bytes(&self, file: &str) -> Vec<u8> {
        let text = &self.files[file];
        if self.latin.contains(file) {
            let letters = text.chars();
            letters
                .map(|letter| u8::try_from(letter).unwrap())
                .collect()
        } else {
            text.clone().into_bytes()
        }
    }

    pub fn remove(&mut self, file: &str) -> String {
        self.files.remove(file).unwrap()
    }

    /// The files read since the last call, in the order of their paths.
    pub fn take_read(&self) -> Vec<String> {
        let mut read = std::mem::take(&mut *self.read.lock().unwrap());
        read.sort();
        read
    }

    /// A file with the facts it has, as a build says that it covers it.
    pub fn covered(&self, file: &str) -> CoveredFile {
        CoveredFile {
            path: path(file),
            facts: self.digest(file),
        }
    }

    /// The facts of all files, for a graph in memory.
    pub fn facts(&self) -> Vec<(RelativePath, FileFacts)> {
        self.files
            .iter()
            .map(|(file, text)| {
                let path = path(file);
                let facts = facts_of(&path, &language(file), "1", text);
                (path, facts)
            })
            .collect()
    }

    /// The digest of the facts of one file.
    pub fn digest(&self, file: &str) -> Digest {
        let facts = facts_of(&path(file), &language(file), "1", &self.files[file]);
        facts.canonical().unwrap().digest()
    }
}

fn language(file: &str) -> Language {
    if file.ends_with(".py") {
        Language::python()
    } else if file.ends_with(".txt") {
        Language::text()
    } else {
        Language::rust()
    }
}

impl ViewSource for Checkout {
    fn list(&self) -> Result<Listing, SourceError> {
        let files = self
            .files
            .iter()
            .map(|(file, text)| ListedFile {
                path: path(file),
                stamp: format!(
                    "{}+{}",
                    Digest::of(text.as_bytes()),
                    self.touched.get(file).unwrap_or(&0)
                ),
                language: language(file),
            })
            .collect();
        Ok(Listing {
            revision: revision(self.commit.unwrap_or('a')),
            layer: Layer::Working,
            at: None,
            selection: SelectionVersion(self.selection),
            files,
            packages: self.packages.clone(),
            gaps: self.gaps.clone(),
            unread: self.unread,
        })
    }

    fn read(&self, file: &ListedFile) -> Result<Vec<u8>, SourceError> {
        let name = file.path.as_str();
        if self.moving.as_deref() == Some(name) {
            return Err(SourceError::Moved);
        }
        self.read.lock().unwrap().push(name.to_owned());
        Ok(self.bytes(name))
    }

    fn is_still(&self, listing: &Listing) -> Result<bool, SourceError> {
        let read = self.read.lock().unwrap().len();
        let moved = self.moves_after.is_some_and(|most| read > most);
        Ok(!moved && self.list()? == *listing)
    }
}

/// Reads statements as [`facts_of`] does, by versions that a test may change.
pub struct Reading {
    pub facts: u32,
    pub rust: &'static str,
    /// Whether reading a file ends in an error.
    pub failing: fn(&str) -> bool,
    /// Whether it ends in a panic.
    pub panicking: fn(&str) -> bool,
    /// Reading the first file ends after the second one was read.
    pub last: Option<(&'static str, &'static str)>,
    /// What happens elsewhere while the first file is read.
    pub meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// The files that were read, and who waits for them.
    pub done: (Mutex<BTreeSet<String>>, Condvar),
}

impl Default for Reading {
    fn default() -> Self {
        Self {
            facts: FactsVersion::CURRENT.0,
            rust: "1",
            failing: |_| false,
            panicking: |_| false,
            last: None,
            meanwhile: Mutex::default(),
            done: <_>::default(),
        }
    }
}

impl Extractor for Reading {
    fn versions(&self) -> Versions {
        Versions {
            facts: FactsVersion(self.facts),
            grammars: BTreeMap::from([
                (Language::rust(), GrammarVersion(self.rust.to_owned())),
                (Language::python(), GrammarVersion("1".to_owned())),
                (Language::text(), GrammarVersion("1".to_owned())),
            ]),
        }
    }

    fn extract(
        &self,
        path: &RelativePath,
        language: &Language,
        bytes: &[u8],
    ) -> Result<FileFacts, ExtractError> {
        if let Some(meanwhile) = self.meanwhile.lock().unwrap().take() {
            meanwhile();
        }
        if (self.failing)(path.as_str()) {
            return Err("the reader ended".into());
        }
        assert!(!(self.panicking)(path.as_str()), "the reader broke");
        let (done, changed) = &self.done;
        if let Some((_, first)) = self.last.filter(|(last, _)| *last == path.as_str()) {
            let waits = |done: &mut BTreeSet<String>| !done.contains(first);
            let patience = Duration::from_secs(20);
            let waited = changed.wait_timeout_while(done.lock().unwrap(), patience, waits);
            if waited.unwrap().1.timed_out() {
                return Err("no other file was read meanwhile".into());
            }
        }
        done.lock().unwrap().insert(path.as_str().to_owned());
        changed.notify_all();
        let grammar = if *language == Language::rust() {
            self.rust
        } else {
            "1"
        };
        // What is not UTF-8 is no letter of a statement.
        let text = String::from_utf8_lossy(bytes).replace('\u{fffd}', "");
        Ok(facts_of(path, language, grammar, &text))
    }
}
