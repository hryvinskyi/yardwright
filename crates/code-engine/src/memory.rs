//! What several questions to one graph read of it.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Arc;

use yw_code_model::facts::{FileModule, Import, Skeleton};
use yw_code_model::gaps::Gap;
use yw_code_model::names::{Directory, Ecosystem, RelativePath};
use yw_code_model::place::Site;
use yw_code_model::reader::{
    DeclarationRow, FileId, FileRow, ImportRow, ModuleDigest, SourceFile, SymbolId, Used,
};
use yw_code_model::recent::Recent;

/// How many rows of one kind stay in memory: more than the widest questions to a large repository
/// read of it, in some ten megabytes.
const MOST_ROWS: usize = 20_000;

/// How many declarations stay in memory by where they stand, in about as much.
const MOST_STANDING: usize = 100_000;

/// The answers of a graph that stands still, by what it was asked for.
///
/// It says nothing of what an answer rests on. A question writes that down each time that it asks,
/// before it looks here. Only what was worked out of many answers says itself what it rests on, and what
/// needs several questions has all of them write into one list while it is being worked out.
pub(crate) struct Memory {
    pub files: Recent<RelativePath, Option<Arc<FileRow>>>,
    pub files_of: Recent<ModuleDigest, Arc<[FileRow]>>,
    /// The files that stand directly in a directory.
    pub files_in: Recent<Directory, Arc<[Beside]>>,
    pub skeletons: Recent<FileId, Option<Arc<Skeleton>>>,
    pub imports: Recent<FileId, Arc<[Import]>>,
    pub hidden: Recent<FileId, Arc<Hiding>>,
    pub named: Recent<String, Arc<Namesakes>>,
    pub declarations: Recent<SymbolId, Option<Arc<DeclarationRow>>>,
    pub members: Recent<SymbolId, Arc<[Arc<DeclarationRow>]>>,
    pub implementations: Recent<String, Arc<[Arc<DeclarationRow>]>>,
    pub subtypes: Recent<String, Arc<[Arc<DeclarationRow>]>>,
    pub aliases: Recent<String, Arc<[ImportRow]>>,
    pub holding: Recent<SymbolId, Arc<Holding>>,
    /// The directories of the packages that a package is built from.
    pub reached: Recent<(Ecosystem, Directory), Arc<BTreeSet<Directory>>>,
    /// The number of the files whose words are not known here.
    pub wordless: Recent<(), usize>,
    /// What all questions since [`Memory::noting`] began rest on; none while nobody asks for it.
    notes: RefCell<Option<BTreeSet<Used>>>,
}

impl Memory {
    /// Does work that asks several questions, and gives everything that they rest on beside its answer.
    pub fn noting<T, E>(
        &self,
        work: impl FnOnce() -> Result<T, E>,
    ) -> Result<(T, BTreeSet<Used>), E> {
        let outer = self.notes.replace(Some(BTreeSet::new()));
        let answer = work();
        let noted = self.notes.replace(outer).unwrap_or_default();
        self.note(&noted);
        Ok((answer?, noted))
    }

    /// Writes down what a question rests on, where somebody wants to know it.
    pub fn note(&self, used: &BTreeSet<Used>) {
        if let Some(notes) = self.notes.borrow_mut().as_mut() {
            notes.extend(used.iter().cloned());
        }
    }
}

/// A file of a directory, and the modules that it declares and other files hold; none when that is
/// not known.
#[derive(Debug)]
pub(crate) struct Beside {
    pub file: Arc<SourceFile>,
    pub children: Option<BTreeSet<FileModule>>,
}

/// Why a file may declare more than is known of it. It rests on nothing but the facts of the file.
pub(crate) struct Hiding {
    /// Something of the whole file that was not read.
    pub of_file: Option<Gap>,
    /// The macros outside every function, each with the modules inside the file that hold it.
    pub macros: Vec<(Vec<String>, Site)>,
    /// The first name outside every function that only the running program knows.
    pub computed: Option<Gap>,
}

/// What gives one type of Python as a value, so that a class may name it as its base.
#[derive(Debug, Default)]
pub(crate) struct Holding {
    /// The variables, the fields, the functions and the other names of the type.
    pub holders: BTreeSet<SymbolId>,
    /// The names that these have anywhere.
    pub names: BTreeSet<String>,
    /// What a question rests on that takes this for an answer.
    pub used: BTreeSet<Used>,
    /// How often it was looked, while this was found out, whether the question has to end.
    pub looks: usize,
}

/// The declarations of a name that fit a question.
#[derive(Debug, Default)]
pub(crate) struct Namesakes {
    /// The ones that fit, among those that were looked at.
    pub rows: Vec<Arc<DeclarationRow>>,
    /// Whether there are more of the name than were looked at.
    pub cut: bool,
}

/// That nothing is there takes room too.
const fn rows<T>(rows: &[T]) -> usize {
    rows.len().saturating_add(1)
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            files: Recent::new(MOST_ROWS, |_| 1),
            files_of: Recent::new(MOST_ROWS, |all| rows(all)),
            files_in: Recent::new(MOST_ROWS, |all| {
                let children = all.iter().filter_map(|one| one.children.as_ref());
                rows(all).saturating_add(children.map(BTreeSet::len).sum())
            }),
            skeletons: Recent::new(MOST_STANDING, |skeleton| {
                let all = skeleton.as_ref();
                all.map_or(1, |all| rows(&all.declarations) + all.macros.len())
            }),
            imports: Recent::new(MOST_ROWS, |all| rows(all)),
            hidden: Recent::new(MOST_ROWS, |hiding| rows(&hiding.macros)),
            named: Recent::new(MOST_ROWS, |all| rows(&all.rows)),
            declarations: Recent::new(MOST_ROWS, |_| 1),
            members: Recent::new(MOST_ROWS, |all| rows(all)),
            implementations: Recent::new(MOST_ROWS, |all| rows(all)),
            subtypes: Recent::new(MOST_ROWS, |all| rows(all)),
            aliases: Recent::new(MOST_ROWS, |all| rows(all)),
            holding: Recent::new(MOST_STANDING, |all| {
                let held = all.holders.len().saturating_add(all.names.len());
                held.saturating_add(all.used.len()).saturating_add(1)
            }),
            reached: Recent::new(MOST_ROWS, |all| all.len().saturating_add(1)),
            wordless: Recent::new(MOST_ROWS, |_| 1),
            notes: RefCell::default(),
        }
    }
}
