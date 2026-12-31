//! What a change does to definitions, files and packages.

mod ends;
mod names;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::answer::{Change, ChangeKind, PairGround};
use yw_code_model::facts::{ChildModule, Condition, DeclarationKind, FileFacts, Visibility};
use yw_code_model::gaps::Gap;
use yw_code_model::interfaces::InterfaceFact;
use yw_code_model::names::RelativePath;
use yw_code_model::reader::{DeclarationRow, FileRow, GraphReader, SymbolId};

use crate::delta::{Delta, FileChange, OperationChange};
use crate::engine::Engine;
use crate::error::EngineError;
use crate::evaluation::Evaluation;
use crate::hidden::{is_unread, unread_file};
use crate::lookups::go_on;
use crate::pairing::{Pairing, Partners, State};
use crate::passages::{Closed, Offered, Pair};
use crate::types::container_of;
use crate::wires::name_of;
use ends::Ends;
use names::Texts;

/// Everything that changed between two states.
pub(crate) struct Comparison {
    /// The changes, those of definitions first, in the order of the files and of the places.
    pub all: Vec<Altered>,
    /// Why there may be more changes than were found.
    pub gaps: Vec<Gap>,
    /// The definitions of the old state that some of their users may not find any more where they
    /// were, or not as members of the same type.
    pub gone: BTreeSet<SymbolId>,
    /// Through what definitions were come to that is there no longer, or not as it was.
    pub closed: Closed,
    pub pairing: Pairing,
    /// The paths that the files which changed in any way had, each with the one that it has now.
    pub changed: BTreeMap<RelativePath, Option<RelativePath>>,
}

/// One change with the definitions that it is of.
pub(crate) struct Altered {
    pub change: Change,
    pub before: Option<Arc<DeclarationRow>>,
    pub after: Option<Arc<DeclarationRow>>,
}

impl Altered {
    fn of_file(kind: ChangeKind, path: RelativePath) -> Self {
        Self {
            change: Change {
                path: Some(path),
                ..change(kind)
            },
            before: None,
            after: None,
        }
    }

    /// Whether some of those who used the old definition may not find it where it was: it is not
    /// there, or fewer may name it.
    fn is_out_of_reach(&self) -> bool {
        match (&self.before, &self.after) {
            (Some(before), Some(after)) => {
                before.file.path != after.file.path
                    || before.qualified != after.qualified
                    || is_narrower(before.declaration.visibility, after.declaration.visibility)
            }
            (Some(_), None) => true,
            (None, _) => false,
        }
    }

    /// The block of the old state that this is of, when it may give its members to another type now, for
    /// another contract or under other conditions. The members themselves are as they were then.
    fn block_before(&self) -> Option<SymbolId> {
        let row = self.before.as_ref()?;
        let is_block = row.declaration.kind == DeclarationKind::Implementation;
        (is_block && self.change.kind == ChangeKind::Signature).then(|| row.id())
    }

    fn position(&self) -> Option<(RelativePath, u32, bool)> {
        let row = self.before.as_ref().or(self.after.as_ref())?;
        let start = row.declaration.site.span.start;
        Some((row.file.path.clone(), start, self.before.is_none()))
    }
}

/// Whether fewer may name a declaration than before.
fn is_narrower(before: Visibility, after: Visibility) -> bool {
    // The one that everybody may name comes first.
    after > before
}

/// An operation of a document that is new, gone or described otherwise.
fn described_otherwise(changed: &OperationChange) -> Option<Altered> {
    let (before, after) = (changed.before.as_ref(), changed.after.as_ref());
    let fact = after.or(before)?;
    let mut altered = Altered::of_file(ChangeKind::Configuration, fact.document.clone());
    if !changed.is_certain {
        let what = match before {
            Some(_) => "still describes it",
            None => "described it before",
        };
        let name = name_of(fact);
        altered.change.detail = Some(format!(
            "{name}: it is not known whether the document {what}"
        ));
        return Some(altered);
    }
    let what = match (before, after) {
        (Some(_), Some(_)) => "changed",
        (Some(_), None) => "removed",
        (None, _) => "added",
    };
    let of = |fact: Option<&'_ InterfaceFact>| fact.and_then(|fact| fact.version.clone());
    let (old, new) = (of(before.or(after)), of(after.or(before)));
    let stated = versions(old.as_ref(), new.as_ref());
    let stated = stated.map_or_else(String::new, |stated| format!(", {stated}"));
    altered.change.detail = Some(format!("{} {what}{stated}", name_of(fact)));
    Some(altered)
}

/// The versions of a document as an answer tells them; none when it states none.
fn versions(before: Option<&String>, after: Option<&String>) -> Option<String> {
    let stated = |version: Option<&String>| version.map_or("none", String::as_str).to_owned();
    match (before, after) {
        (None, None) => None,
        (Some(before), Some(after)) if before == after => Some(format!("version {after}")),
        _ => Some(format!("version {} -> {}", stated(before), stated(after))),
    }
}

impl Comparison {
    /// Compares what the files of a delta say.
    pub fn of<R: GraphReader + ?Sized>(
        before_engine: &Engine<'_, R>,
        after_engine: &Engine<'_, R>,
        delta: &Delta,
    ) -> Result<Self, EngineError> {
        let (before, after) = (&before_engine.question(), &after_engine.question());
        let budgets = (before_engine.budget(), after_engine.budget());
        let mut files: Vec<Pair> = Vec::new();
        let mut gaps = Vec::new();
        let mut unsure = Unsure::default();
        for file in &delta.files {
            files.push(rows_of((before, after), file, &mut gaps, &mut unsure)?);
        }
        gaps.extend(gaps_of_documents(before, after, delta)?);
        let sources = |row: Option<&FileRow>| row.map(|row| Arc::clone(&row.file));
        let old: Vec<_> = files
            .iter()
            .filter_map(|(old, _)| sources(old.as_deref()))
            .collect();
        let new: Vec<_> = files
            .iter()
            .filter_map(|(_, new)| sources(new.as_deref()))
            .collect();
        let paths = files.iter().filter_map(|(old, new)| {
            let (old, new) = (old.as_ref()?, new.as_ref()?);
            Some((old.file.path.clone(), new.file.path.clone()))
        });
        let old = State::of(&before.lookups, &old)?;
        let new = State::of(&after.lookups, &new)?;
        let pairing = Pairing::of(&old, &new, paths.collect(), budgets.0)?;

        let texts = (
            Texts::of(before, files.iter().filter_map(|(old, _)| old.as_deref()))?,
            Texts::of(after, files.iter().filter_map(|(_, new)| new.as_deref()))?,
        );

        let ends = Ends::between((before_engine, after_engine), &pairing, delta);
        let mut all = Vec::new();
        for row in &old.rows {
            go_on(budgets.0)?;
            all.extend(match pairing.pairs.get(&row.id()) {
                Some((old, new)) => {
                    changed((before, after), (&texts, &ends), &pairing, (old, new))?
                }
                None => Some(Altered {
                    change: with_partners(
                        Change {
                            before: Some(before.address(row)),
                            detail: unsure.still_there.contains(&row.file.path).then(|| {
                                "it is not known whether the file still has it".to_owned()
                            }),
                            ..change(ChangeKind::Removed)
                        },
                        after,
                        pairing.partners_after.get(&row.id()),
                    ),
                    before: Some(Arc::clone(row)),
                    after: None,
                }),
            });
        }
        for row in new.rows.iter().filter(|row| !pairing.has_pair(row.id())) {
            go_on(budgets.1)?;
            all.push(Altered {
                change: with_partners(
                    Change {
                        after: Some(after.address(row)),
                        detail: unsure
                            .there_before
                            .contains(&row.file.path)
                            .then(|| "it is not known whether the file had it before".to_owned()),
                        ..change(ChangeKind::Added)
                    },
                    before,
                    pairing.partners_before.get(&row.id()),
                ),
                before: None,
                after: Some(Arc::clone(row)),
            });
        }
        all.sort_by_cached_key(Altered::position);
        for pair in &files {
            all.extend(outside_definitions((before, after), (&texts, &ends), pair)?);
        }
        for (manifest, dependency) in &delta.dependencies {
            let mut altered = Altered::of_file(ChangeKind::Dependency, manifest.clone());
            altered.change.dependency = Some(dependency.clone());
            let hidden = (
                hiding(before, Some(manifest))?,
                hiding(after, Some(manifest))?,
            );
            altered.change.detail = if dependency.after.is_none() && !hidden.1.is_empty() {
                Some("it is not known whether the manifest still names it".to_owned())
            } else if dependency.before.is_none() && !hidden.0.is_empty() {
                Some("it is not known whether the manifest named it before".to_owned())
            } else {
                None
            };
            gaps.extend(hidden.0);
            gaps.extend(hidden.1);
            all.push(altered);
        }
        for path in &delta.configuration {
            gaps.extend(hiding(before, Some(path))?);
            gaps.extend(hiding(after, Some(path))?);
            all.push(Altered::of_file(ChangeKind::Configuration, path.clone()));
        }
        all.extend(delta.interfaces.iter().filter_map(described_otherwise));
        for changed in &delta.documents {
            let mut altered = Altered::of_file(ChangeKind::Configuration, changed.document.clone());
            altered.change.detail = versions(changed.before.as_ref(), changed.after.as_ref());
            all.push(altered);
        }
        for path in &delta.evidence {
            all.push(Altered::of_file(ChangeKind::Evidence, path.clone()));
        }
        let changed = delta.files.iter();
        let changed = changed.filter_map(|file| Some((file.before.clone()?, file.after.clone())));
        let gone = all.iter().filter(|altered| altered.is_out_of_reach());
        let gone = gone.filter_map(|altered| altered.before.as_ref());
        let mut gone: BTreeSet<SymbolId> = gone.map(|row| row.id()).collect();
        let mut closed = Closed::between(before_engine, after_engine, &files)?;
        let blocks: BTreeSet<SymbolId> = all.iter().filter_map(Altered::block_before).collect();
        let is_held = |row: &&Arc<DeclarationRow>| {
            container_of(row).is_some_and(|holder| blocks.contains(&holder))
        };
        for member in old.rows.iter().filter(is_held) {
            gone.insert(member.id());
            closed.ends.insert(member.id(), Arc::clone(member));
        }
        for row in all.iter().filter_map(|altered| altered.before.as_ref()) {
            // The walk goes to all who use what changed itself, and once is enough.
            closed.ends.remove(&row.id());
        }
        Ok(Self {
            all,
            gaps,
            gone,
            closed,
            changed: changed.collect(),
            pairing,
        })
    }
}

const fn change(kind: ChangeKind) -> Change {
    Change {
        kind,
        before: None,
        after: None,
        grounds: Vec::new(),
        partners: Vec::new(),
        dependency: None,
        path: None,
        detail: None,
    }
}

/// The files of which the other state may hold more than is known of it.
#[derive(Default)]
struct Unsure {
    /// Files of the old state, by their paths there: the new state may still have what it does not
    /// know.
    still_there: BTreeSet<RelativePath>,
    /// Files of the new state, by their paths there: the old state may have had it already.
    there_before: BTreeSet<RelativePath>,
}

/// A file in both states, with what is not known of it. A state that does not list the file may
/// know why it did not read it.
fn rows_of<R: GraphReader + ?Sized>(
    (before, after): (&Evaluation<'_, R>, &Evaluation<'_, R>),
    file: &FileChange,
    gaps: &mut Vec<Gap>,
    unsure: &mut Unsure,
) -> Result<Pair, EngineError> {
    let (old, new) = (file.before.as_ref(), file.after.as_ref());
    let hidden = (hiding(before, old.or(new))?, hiding(after, new.or(old))?);
    if !hidden.1.is_empty() {
        unsure.still_there.extend(old.cloned());
    }
    if !hidden.0.is_empty() {
        unsure.there_before.extend(new.cloned());
    }
    gaps.extend(hidden.0);
    gaps.extend(hidden.1);
    let rows = (row_of(before, old)?, row_of(after, new)?);
    let unread = |row: &&Arc<FileRow>| is_unread(&row.file);
    let mut unread = rows.0.iter().chain(&rows.1).filter(unread).peekable();
    if unread.peek().is_some() {
        // A document may have no operation in one of the states. It is read the same way in both.
        let knows = match (old, new) {
            (Some(path), _) if is_a_document(before, path)? => Some((before, path)),
            (_, Some(path)) => Some((after, path)),
            (Some(path), None) => Some((before, path)),
            (None, None) => None,
        };
        if let Some((state, path)) = knows {
            let gap = unread_file(&state.lookups, path.clone())?;
            gaps.extend(unread.map(|row| Gap {
                path: Some(row.file.path.clone()),
                ..gap.clone()
            }));
        }
    }
    Ok(rows)
}

fn row_of<R: GraphReader + ?Sized>(
    state: &Evaluation<'_, R>,
    path: Option<&RelativePath>,
) -> Result<Option<Arc<FileRow>>, EngineError> {
    match path {
        Some(path) => state.lookups.file(path),
        None => Ok(None),
    }
}

/// Why a state may hold more of a file than is known of it.
fn hiding<R: GraphReader + ?Sized>(
    state: &Evaluation<'_, R>,
    path: Option<&RelativePath>,
) -> Result<Vec<Gap>, EngineError> {
    match path {
        Some(path) => state.lookups.hiding_gaps(Some(path)),
        None => Ok(Vec::new()),
    }
}

/// Whether a state reads the operations of a file, or knows that there are some.
fn is_a_document<R: GraphReader + ?Sized>(
    state: &Evaluation<'_, R>,
    path: &RelativePath,
) -> Result<bool, EngineError> {
    let lookups = &state.lookups;
    Ok(lookups.describes_operations(path)? || lookups.unread_documents()?.contains_key(path))
}

/// What is not known of the documents that changed, and of those that only one of the states read
/// whole.
fn gaps_of_documents<R: GraphReader + ?Sized>(
    before: &Evaluation<'_, R>,
    after: &Evaluation<'_, R>,
    delta: &Delta,
) -> Result<BTreeSet<Gap>, EngineError> {
    let operations = delta.interfaces.iter();
    let operations = operations.flat_map(|change| change.before.iter().chain(&change.after));
    let files = delta.files.iter();
    let changed: BTreeSet<&RelativePath> = operations
        .map(|fact| &fact.document)
        .chain(delta.documents.iter().map(|change| &change.document))
        .chain(files.flat_map(|file| file.before.iter().chain(&file.after)))
        .collect();
    let old = before.lookups.unread_documents()?;
    let new = after.lookups.unread_documents()?;
    let mut gaps = BTreeSet::new();
    for (own, other) in [(&old, &new), (&new, &old)] {
        for (document, unread) in own.iter() {
            if changed.contains(document) || !other.contains_key(document) {
                gaps.extend(unread.iter().cloned());
            }
        }
    }
    Ok(gaps)
}

/// Tells the definitions that fit equally well, and how many more of them there are.
fn with_partners<R: GraphReader + ?Sized>(
    change: Change,
    state: &Evaluation<'_, R>,
    partners: Option<&Arc<Partners>>,
) -> Change {
    let Some(partners) = partners else {
        return change;
    };
    let more = match partners.more {
        0 => None,
        1 => Some("1 more fits as well".to_owned()),
        more => Some(format!("{more} more fit as well")),
    };
    let details: Vec<String> = change.detail.into_iter().chain(more).collect();
    Change {
        partners: partners
            .first
            .iter()
            .map(|row| state.address(row))
            .collect(),
        detail: (!details.is_empty()).then(|| details.join("; ")),
        ..change
    }
}

/// What became of a definition that is there in both states; none when nothing did, or nothing but
/// what became of the definition or the block that holds it.
fn changed<'c, R: GraphReader + ?Sized>(
    (before, after): (&Evaluation<'_, R>, &Evaluation<'_, R>),
    (texts, ends): (&'c (Texts, Texts), &Ends<'c, '_, R>),
    pairing: &Pairing,
    (old, new): (&'c Arc<DeclarationRow>, &'c Arc<DeclarationRow>),
) -> Result<Option<Altered>, EngineError> {
    let (one, other) = (&old.declaration, &new.declaration);
    let has_moved = old.file.path != new.file.path;
    let is_held_the_same = one.container.is_some() && pairing.share_home(old, new);
    let stated = || {
        let others = ends.others(&texts.0.stated(old), &texts.1.stated(new));
        others.map(|others| names::detail(&others))
    };
    let used = || {
        let others = ends.others(&texts.0.used(old), &texts.1.used(new));
        others.map(|others| names::detail(&others))
    };
    let (kind, detail) = if one.name != other.name {
        // A block has no name of its own: it is that of its type.
        if one.kind == DeclarationKind::Implementation {
            return Ok(None);
        }
        (ChangeKind::Renamed, None)
    } else if one.signature != other.signature || one.visibility != other.visibility {
        // Who may name it is what its users depend on too, and no digest holds it.
        (ChangeKind::Signature, None)
    } else if let Some(detail) = stated()? {
        // An import can give a type of the same text another meaning, and its users depend on that.
        (ChangeKind::Signature, Some(detail))
    } else if one.body != other.body {
        (ChangeKind::Body, None)
    } else if let Some(detail) = used()? {
        (ChangeKind::Body, Some(detail))
    } else if is_held_the_same || (!has_moved && old.qualified == new.qualified) {
        return Ok(None);
    } else {
        (ChangeKind::Moved, None)
    };
    let mut grounds = Vec::new();
    if has_moved || old.qualified != new.qualified {
        // Two empty bodies have nothing in common.
        if one.body == other.body && one.tokens > 0 {
            grounds.push(PairGround::SameBody);
        }
        if one.signature == other.signature {
            grounds.push(PairGround::SameSignature);
        }
        if has_moved && pairing.paths.get(&old.file.path) == Some(&new.file.path) {
            grounds.push(PairGround::FileRenamed);
        }
    }
    Ok(Some(Altered {
        change: Change {
            before: Some(before.address(old)),
            after: Some(after.address(new)),
            grounds,
            detail,
            ..change(kind)
        },
        before: Some(Arc::clone(old)),
        after: Some(Arc::clone(new)),
    }))
}

/// What a file says to others apart from what it declares: its names for them and its place among
/// the modules.
#[derive(PartialEq)]
struct Offers<'f> {
    imports: Vec<Offered<'f>>,
    children: &'f [ChildModule],
    conditions: &'f [Condition],
}

/// The changes of a file that are of no definition it has. One that only passes names on is told of
/// by this alone, also when it is new, gone or another module now.
fn outside_definitions<'c, R: GraphReader + ?Sized>(
    (before, after): (&Evaluation<'_, R>, &Evaluation<'_, R>),
    (texts, ends): (&'c (Texts, Texts), &Ends<'c, '_, R>),
    (old, new): &'c Pair,
) -> Result<Vec<Altered>, EngineError> {
    let Some(path) = new.as_ref().or(old.as_ref()).map(|row| &row.file.path) else {
        return Ok(Vec::new());
    };
    let facts = (
        facts_of(before, old.as_deref())?,
        facts_of(after, new.as_deref())?,
    );
    let one = facts.0.as_deref().zip(old.as_deref());
    let other = facts.1.as_deref().zip(new.as_deref());
    let mut changes = Vec::new();
    let is_offered_otherwise = match (one, other) {
        (Some(one), Some(other)) => {
            let offered = offers(one);
            let has_moved = one.1.file.module != other.1.file.module;
            offered != offers(other) || (has_moved && !offered.is_nothing())
        }
        (Some(one), None) | (None, Some(one)) => !offers(one).is_nothing(),
        (None, None) => false,
    };
    if is_offered_otherwise {
        changes.push(Altered::of_file(ChangeKind::Configuration, path.clone()));
    }
    if let (Some((_, old)), Some((_, new))) = (one, other) {
        let (old, new) = (texts.0.outside(old), texts.1.outside(new));
        // What stands there runs in the order of the text.
        if old.in_order() != new.in_order() || !ends.others(&old, &new)?.is_empty() {
            changes.push(Altered::of_file(ChangeKind::Body, path.clone()));
        }
    }
    Ok(changes)
}

fn facts_of<R: GraphReader + ?Sized>(
    state: &Evaluation<'_, R>,
    row: Option<&FileRow>,
) -> Result<Option<Arc<FileFacts>>, EngineError> {
    match row {
        Some(row) => state.lookups.facts(&row.file),
        None => Ok(None),
    }
}

fn offers<'f>((facts, row): (&'f FileFacts, &'f FileRow)) -> Offers<'f> {
    Offers {
        imports: Offered::all(facts),
        children: &facts.children,
        conditions: &row.file.conditions,
    }
}

impl Offers<'_> {
    const fn is_nothing(&self) -> bool {
        self.imports.is_empty() && self.children.is_empty()
    }
}
