//! What differs between two states of a repository, file by file and package by package.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use serde::Serialize;
use yw_code_model::answer::DependencyChange;
use yw_code_model::digest::Digest;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::interfaces::InterfaceFact;
use yw_code_model::names::{Ecosystem, RelativePath};
use yw_code_model::packages::{Dependency, Package};
use yw_code_model::reader::{GapScope, GraphReader};

use crate::error::EngineError;
use crate::explore::Unlimited;
use crate::lookups::{Lookups, UnreadDocuments};
use crate::wires::Operation;

/// What differs between two states of one repository.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Delta {
    /// The files that are new, gone, renamed or have other bytes, in the order of their paths.
    pub files: Vec<FileChange>,
    /// The packages that are needed otherwise, each with the manifest that names it.
    pub dependencies: Vec<(RelativePath, DependencyChange)>,
    /// The manifests that say otherwise which packages there are and how their code is named.
    pub configuration: Vec<RelativePath>,
    /// The operations that a document describes otherwise.
    pub interfaces: Vec<OperationChange>,
    /// The documents that have another version and describe the same operations.
    pub documents: Vec<DocumentChange>,
    /// The files of which something else is known although they did not change. Two states do not
    /// tell it: whoever took in the evidence adds them.
    pub evidence: Vec<RelativePath>,
    /// The files that neither state read and that may have another text all the same, in the order of
    /// their paths. Two states tell it of every such file: whoever can compare the texts takes out
    /// those that are the same.
    pub unread: Vec<RelativePath>,
    /// The directories of the new state that may not be opened, so that any file may stand in them. A
    /// state does not tell them from files: whoever listed its files adds them.
    pub closed: Vec<RelativePath>,
}

/// A file that is not the same in both states.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileChange {
    /// Its path before; none when it is new.
    pub before: Option<RelativePath>,
    /// Its path after; none when it is gone.
    pub after: Option<RelativePath>,
}

/// An operation of a document that is not the same in both states.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OperationChange {
    /// The operation before; none when it is new.
    pub before: Option<InterfaceFact>,
    /// The operation after; none when it is gone.
    pub after: Option<InterfaceFact>,
    /// Whether the document was read whole in the state that does not know the operation. Otherwise
    /// the document may describe it there all the same.
    pub is_certain: bool,
}

/// A document of which only the version is another one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentChange {
    /// The document.
    pub document: RelativePath,
    /// Its version before.
    pub before: Option<String>,
    /// Its version after.
    pub after: Option<String>,
}

impl Delta {
    /// Compares two states. A file that has the bytes of one that is gone, and is the only one that
    /// has them, is that file under another path.
    ///
    /// # Errors
    /// [`EngineError::Read`] when one of the states cannot be read.
    pub fn between<B, A>(before: &B, after: &A) -> Result<Self, EngineError>
    where
        B: GraphReader + ?Sized,
        A: GraphReader + ?Sized,
    {
        let unread_before = unread_files(before)?;
        let mut unread_in_both = unread_files(after)?;
        unread_in_both.retain(|path, _| unread_before.contains_key(path));
        let (before, after) = (
            Lookups::new(before, &Unlimited, Rc::default()),
            Lookups::new(after, &Unlimited, Rc::default()),
        );
        let packages = (before.packages()?, after.packages()?);
        let documents = (before.interfaces()?, after.interfaces()?);
        let unread = (before.unread_documents()?, after.unread_documents()?);
        let interfaces = changed_operations((&documents.0, &unread.0), (&documents.1, &unread.1));
        Ok(Self {
            files: changed_files(&contents(&before)?, &contents(&after)?),
            dependencies: changed_dependencies(&packages.0, &packages.1),
            configuration: changed_manifests(&packages.0, &packages.1),
            documents: changed_documents(&documents.0, &documents.1, &interfaces),
            interfaces,
            evidence: Vec::new(),
            unread: unread_in_both.into_keys().collect(),
            closed: Vec::new(),
        })
    }

    /// Says that a file which is gone and one that is new are one file, as a history knows it. It
    /// changes nothing when one of them is there in both states.
    #[must_use]
    pub fn with_renamed(mut self, before: &RelativePath, after: &RelativePath) -> Self {
        let gone = self
            .files
            .iter()
            .position(|file| file.before.as_ref() == Some(before) && file.after.is_none());
        let new = self
            .files
            .iter()
            .position(|file| file.before.is_none() && file.after.as_ref() == Some(after));
        if let (Some(gone), Some(new)) = (gone, new) {
            // The files stand in the order of the paths that they had.
            if let Some(file) = self.files.get_mut(gone) {
                file.after = Some(after.clone());
            }
            self.files.remove(new);
        }
        self
    }
}

impl FileChange {
    fn path(&self) -> Option<&RelativePath> {
        self.before.as_ref().or(self.after.as_ref())
    }
}

/// The files and the closed directories that a state knows of and did not read, each with the reason. A
/// manifest that declares a package holds no code, however little of it is understood.
pub(crate) fn unread_files<R: GraphReader + ?Sized>(
    reader: &R,
) -> Result<BTreeMap<RelativePath, Gap>, EngineError> {
    let packages = reader.packages()?;
    let mut unread = BTreeMap::new();
    for gap in reader.gaps(GapScope::Listed, usize::MAX)? {
        if let Some(path) = gap.path.clone().filter(|_| hides_a_file(gap.reason))
            && !unread.contains_key(&path)
            && packages.iter().all(|package| package.manifest != path)
            && reader.file(&path)?.is_none()
        {
            unread.insert(path, gap);
        }
    }
    Ok(unread)
}

/// Whether a gap says that a file was not read at all.
const fn hides_a_file(reason: GapReason) -> bool {
    matches!(
        reason,
        GapReason::GrammarError
            | GapReason::FileTooLarge
            | GapReason::UnknownLanguage
            | GapReason::TooManyFacts
            | GapReason::TextUnavailable
            | GapReason::Restricted
    )
}

fn contents<R: GraphReader + ?Sized>(
    lookups: &Lookups<'_, R>,
) -> Result<BTreeMap<RelativePath, Digest>, EngineError> {
    let files = lookups.files()?.into_iter();
    Ok(files
        .map(|row| (row.file.path.clone(), row.file.content))
        .collect())
}

fn changed_files(
    before: &BTreeMap<RelativePath, Digest>,
    after: &BTreeMap<RelativePath, Digest>,
) -> Vec<FileChange> {
    let gone = only_in(before, after);
    let new = only_in(after, before);
    let mut files: Vec<FileChange> = Vec::new();
    for (path, content) in before {
        let renamed = match (gone.get(content), new.get(content)) {
            (Some(gone), Some(new)) if gone.as_slice() == [path] => match new.as_slice() {
                [new] => Some((*new).clone()),
                _ => None,
            },
            _ => None,
        };
        let is_there = after.get(path);
        if is_there != Some(content) {
            files.push(FileChange {
                before: Some(path.clone()),
                after: is_there.map(|_| path.clone()).or(renamed),
            });
        }
    }
    let taken: BTreeSet<RelativePath> =
        files.iter().filter_map(|file| file.after.clone()).collect();
    for path in after.keys() {
        if !before.contains_key(path) && !taken.contains(path) {
            files.push(FileChange {
                before: None,
                after: Some(path.clone()),
            });
        }
    }
    files.sort_by(|one, other| one.path().cmp(&other.path()));
    files
}

/// The paths that only the first state has, by what the files hold.
fn only_in<'p>(
    one: &'p BTreeMap<RelativePath, Digest>,
    other: &BTreeMap<RelativePath, Digest>,
) -> BTreeMap<Digest, Vec<&'p RelativePath>> {
    let mut only: BTreeMap<Digest, Vec<&RelativePath>> = BTreeMap::new();
    for (path, content) in one {
        if !other.contains_key(path) {
            only.entry(*content).or_default().push(path);
        }
    }
    only
}

/// A dependency by what names it.
type Needed<'p> = (&'p RelativePath, &'p Ecosystem, &'p str);

/// The versions of a dependency, over all packages that need it.
#[derive(Default, PartialEq, Eq)]
struct Versions<'p> {
    locked: BTreeSet<&'p str>,
    /// Those that the manifest admits.
    required: BTreeSet<&'p str>,
}

impl Versions<'_> {
    /// The versions as an answer tells them beside those of the other state.
    fn told(&self, other: Option<&Self>) -> Vec<String> {
        // Where the lock file holds the same, only the manifest says what is other.
        let is_locked_alike = other.is_some_and(|other| other.locked == self.locked);
        let told = if self.locked.is_empty() || is_locked_alike {
            &self.required
        } else {
            &self.locked
        };
        told.iter().map(|one| (*one).to_owned()).collect()
    }
}

fn versions(packages: &[Package]) -> BTreeMap<Needed<'_>, Versions<'_>> {
    let mut all: BTreeMap<Needed<'_>, Versions<'_>> = BTreeMap::new();
    for package in packages {
        for dependency in &package.dependencies {
            let needed = (
                &dependency.manifest,
                &package.ecosystem,
                dependency.name.as_str(),
            );
            let versions = all.entry(needed).or_default();
            versions.required.extend(dependency.requirement.as_deref());
            versions
                .locked
                .extend(dependency.locked.iter().map(String::as_str));
        }
    }
    all
}

fn changed_dependencies(
    before: &[Package],
    after: &[Package],
) -> Vec<(RelativePath, DependencyChange)> {
    let (before, after) = (versions(before), versions(after));
    let needed: BTreeSet<&Needed<'_>> = before.keys().chain(after.keys()).collect();
    needed
        .into_iter()
        .filter(|needed| before.get(*needed) != after.get(*needed))
        .map(|needed| {
            let (manifest, ecosystem, package) = *needed;
            let (old, new) = (before.get(needed), after.get(needed));
            let change = DependencyChange {
                ecosystem: ecosystem.clone(),
                package: package.to_owned(),
                before: old.map(|old| old.told(new)),
                after: new.map(|new| new.told(old)),
            };
            (manifest.clone(), change)
        })
        .collect()
}

/// A package without all that says nothing of how names lead to its code or out of it.
fn naming(package: &Package) -> Package {
    let dependencies = package.dependencies.iter().map(|dependency| Dependency {
        requirement: None,
        locked: Vec::new(),
        site: None,
        ..dependency.clone()
    });
    // A dependency that is new or gone is a change of its own.
    let dependencies =
        dependencies.filter(|one| one.local.is_some() || !one.imported_as.is_empty());
    Package {
        version: None,
        dependencies: dependencies.collect(),
        ..package.clone()
    }
}

fn changed_manifests(before: &[Package], after: &[Package]) -> Vec<RelativePath> {
    let of = |packages: &[Package]| -> BTreeSet<Package> { packages.iter().map(naming).collect() };
    let (before, after) = (of(before), of(after));
    let changed: BTreeSet<RelativePath> = before
        .symmetric_difference(&after)
        .map(|package| package.manifest.clone())
        .collect();
    changed.into_iter().collect()
}

/// Everything that documents describe, by the operation. One document can describe an operation twice.
type Descriptions<'f> = BTreeMap<(&'f RelativePath, Operation), BTreeSet<&'f InterfaceFact>>;

fn descriptions(facts: &[InterfaceFact]) -> Descriptions<'_> {
    let mut all = Descriptions::new();
    for fact in facts {
        let operation = (&fact.document, Operation::in_document(fact));
        all.entry(operation).or_default().insert(fact);
    }
    all
}

/// The operations that are new, gone or described otherwise. Where a document describes one, by which
/// version of it and which code belongs to it makes it no other operation.
fn changed_operations(
    (before, unread_before): (&[InterfaceFact], &UnreadDocuments),
    (after, unread_after): (&[InterfaceFact], &UnreadDocuments),
) -> Vec<OperationChange> {
    let (before, after) = (descriptions(before), descriptions(after));
    let said = |facts: Option<&BTreeSet<&InterfaceFact>>| -> BTreeSet<_> {
        let facts = facts.into_iter().flatten();
        facts
            .map(|fact| (fact.operation.clone(), fact.content))
            .collect()
    };
    let operations: BTreeSet<_> = before.keys().chain(after.keys()).collect();
    operations
        .into_iter()
        .map(|operation| (operation.0, before.get(operation), after.get(operation)))
        .filter(|(_, old, new)| said(*old) != said(*new))
        .map(|(document, old, new)| {
            let first = |facts: Option<&BTreeSet<&InterfaceFact>>| {
                facts.and_then(|facts| facts.first().map(|fact| (*fact).clone()))
            };
            OperationChange {
                before: first(old),
                after: first(new),
                is_certain: (old.is_some() || !unread_before.contains_key(document))
                    && (new.is_some() || !unread_after.contains_key(document)),
            }
        })
        .collect()
}

fn changed_documents(
    before: &[InterfaceFact],
    after: &[InterfaceFact],
    operations: &[OperationChange],
) -> Vec<DocumentChange> {
    let versions = |facts: &[InterfaceFact]| -> BTreeMap<RelativePath, Option<String>> {
        let facts = facts.iter();
        facts
            .map(|fact| (fact.document.clone(), fact.version.clone()))
            .collect()
    };
    let told: BTreeSet<&RelativePath> = operations
        .iter()
        .flat_map(|change| change.before.iter().chain(&change.after))
        .map(|fact| &fact.document)
        .collect();
    let mut after = versions(after);
    versions(before)
        .into_iter()
        .filter(|(document, _)| !told.contains(document))
        .filter_map(|(document, before)| {
            let after = after.remove(&document)?;
            (before != after).then_some(DocumentChange {
                document,
                before,
                after,
            })
        })
        .collect()
}
