//! What a change does to definitions, files and packages.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::answer::{Address, Change, ChangeKind, PairGround};
use yw_code_model::facts::{
    ChildModule, Condition, DeclarationKind, FileFacts, Import, NamePath, ReferenceRole, Target,
};
use yw_code_model::gaps::Gap;
use yw_code_model::names::RelativePath;
use yw_code_model::reader::{
    DeclarationRow, FileRow, GraphReader, ReferenceRow, SourceFile, SymbolId,
};

use crate::delta::Delta;
use crate::error::EngineError;
use crate::evaluation::Evaluation;
use crate::pairing::{Pairing, State};

/// Everything that changed between two states.
pub(crate) struct Comparison {
    /// The changes, those of definitions first, in the order of the files and of the places.
    pub all: Vec<Altered>,
    /// Why there may be more changes than were found.
    pub gaps: Vec<Gap>,
    pairing: Pairing,
    /// The paths of the files that changed in any way.
    changed: BTreeMap<RelativePath, Option<RelativePath>>,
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

    /// Whether what used the old definition cannot find it where it was.
    pub fn is_elsewhere(&self) -> bool {
        match (&self.before, &self.after) {
            (Some(before), Some(after)) => {
                before.file.path != after.file.path || before.qualified != after.qualified
            }
            (Some(_), None) => true,
            (None, _) => false,
        }
    }

    fn position(&self) -> Option<(RelativePath, u32, bool)> {
        let row = self.before.as_ref().or(self.after.as_ref())?;
        let start = row.declaration.site.span.start;
        Some((row.file.path.clone(), start, self.before.is_none()))
    }
}

impl Comparison {
    /// Compares what the files of a delta say.
    pub fn of<R: GraphReader + ?Sized>(
        before: &Evaluation<'_, R>,
        after: &Evaluation<'_, R>,
        delta: &Delta,
    ) -> Result<Self, EngineError> {
        let (mut old, mut new) = (Vec::new(), Vec::new());
        let mut both = Vec::new();
        let mut gaps = Vec::new();
        for file in &delta.files {
            let old_row = row_of(before, file.before.as_ref(), &mut gaps)?;
            let new_row = row_of(after, file.after.as_ref(), &mut gaps)?;
            old.extend(old_row.iter().map(|row| Arc::clone(&row.file)));
            new.extend(new_row.iter().map(|row| Arc::clone(&row.file)));
            both.extend(old_row.zip(new_row));
        }
        let paths = both
            .iter()
            .map(|(old, new)| (old.file.path.clone(), new.file.path.clone()))
            .collect();
        let old = State::of(&before.lookups, &old)?;
        let new = State::of(&after.lookups, &new)?;
        let pairing = Pairing::of(&old, &new, paths);

        let mut all = Vec::new();
        for row in &old.rows {
            all.extend(match pairing.pairs.get(&row.id()) {
                Some((old, new)) => changed(before, after, &pairing, old, new),
                None => Some(Altered {
                    change: Change {
                        before: Some(before.address(row)),
                        partners: addresses(after, pairing.partners_after.get(&row.id())),
                        ..change(ChangeKind::Removed)
                    },
                    before: Some(Arc::clone(row)),
                    after: None,
                }),
            });
        }
        for row in new.rows.iter().filter(|row| !pairing.has_pair(row.id())) {
            all.push(Altered {
                change: Change {
                    after: Some(after.address(row)),
                    partners: addresses(before, pairing.partners_before.get(&row.id())),
                    ..change(ChangeKind::Added)
                },
                before: None,
                after: Some(Arc::clone(row)),
            });
        }
        all.sort_by_cached_key(Altered::position);
        for (old, new) in &both {
            all.extend(outside_definitions(before, after, old, new)?);
        }
        for (manifest, dependency) in &delta.dependencies {
            let mut altered = Altered::of_file(ChangeKind::Dependency, manifest.clone());
            altered.change.dependency = Some(dependency.clone());
            all.push(altered);
        }
        for path in delta.configuration.iter().chain(&delta.interfaces) {
            all.push(Altered::of_file(ChangeKind::Configuration, path.clone()));
        }
        for path in &delta.evidence {
            all.push(Altered::of_file(ChangeKind::Evidence, path.clone()));
        }
        let changed = delta.files.iter();
        let changed = changed.filter_map(|file| Some((file.before.clone()?, file.after.clone())));
        Ok(Self {
            all,
            gaps,
            changed: changed.collect(),
            pairing,
        })
    }

    /// The same use after the change: the one that stands at the same count among those that its
    /// definition makes of the name. None when it is no longer there.
    pub fn use_after<R: GraphReader + ?Sized>(
        &self,
        before: &Evaluation<'_, R>,
        after: &Evaluation<'_, R>,
        reference: &ReferenceRow,
    ) -> Result<Option<ReferenceRow>, EngineError> {
        let path = &reference.file.path;
        let new_path = match self.changed.get(path) {
            None => path,
            Some(Some(path)) => path,
            Some(None) => return Ok(None),
        };
        let Some(file) = after.lookups.file(new_path)? else {
            return Ok(None);
        };
        let source = match reference.source() {
            None => None,
            // A file with the same bytes declares the same.
            Some(id) if !self.changed.contains_key(path) => Some(id.local),
            Some(id) => match self.pairing.pairs.get(&id) {
                Some((_, new)) if new.file.path == *new_path => Some(new.declaration.id),
                _ => return Ok(None),
            },
        };
        let own = &reference.reference;
        let Some(facts) = before.lookups.facts(&reference.file)? else {
            return Ok(None);
        };
        let alike = facts.references.iter().filter(|other| {
            other.source == own.source && other.name == own.name && other.role == own.role
        });
        let count = alike.take_while(|other| other.id != own.id).count();
        let Some(facts) = after.lookups.facts(&file.file)? else {
            return Ok(None);
        };
        let mut alike = facts.references.iter().filter(|other| {
            other.source == source && other.name == own.name && other.role == own.role
        });
        Ok(alike.nth(count).map(|found| ReferenceRow {
            file: file.file,
            reference: found.clone(),
        }))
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

fn row_of<R: GraphReader + ?Sized>(
    state: &Evaluation<'_, R>,
    path: Option<&RelativePath>,
    gaps: &mut Vec<Gap>,
) -> Result<Option<FileRow>, EngineError> {
    let Some(path) = path else {
        return Ok(None);
    };
    gaps.extend(state.lookups.hiding_gaps(Some(path))?);
    state.lookups.file(path)
}

fn addresses<R: GraphReader + ?Sized>(
    state: &Evaluation<'_, R>,
    rows: Option<&Vec<Arc<DeclarationRow>>>,
) -> Vec<Address> {
    let mut addresses: Vec<Address> = rows
        .into_iter()
        .flatten()
        .map(|row| state.address(row))
        .collect();
    addresses.sort();
    addresses
}

/// What became of a definition that is there in both states; none when nothing did, or nothing but
/// what became of the definition or the block that holds it.
fn changed<R: GraphReader + ?Sized>(
    before: &Evaluation<'_, R>,
    after: &Evaluation<'_, R>,
    pairing: &Pairing,
    old: &Arc<DeclarationRow>,
    new: &Arc<DeclarationRow>,
) -> Option<Altered> {
    let (one, other) = (&old.declaration, &new.declaration);
    let has_moved = old.file.path != new.file.path;
    let is_held_the_same = one.container.is_some() && pairing.share_home(old, new);
    let kind = if one.name != other.name {
        // A block has no name of its own: it is that of its type.
        if one.kind == DeclarationKind::Implementation {
            return None;
        }
        ChangeKind::Renamed
    } else if one.signature != other.signature {
        ChangeKind::Signature
    } else if one.body != other.body {
        ChangeKind::Body
    } else if is_held_the_same || (!has_moved && old.qualified == new.qualified) {
        return None;
    } else {
        ChangeKind::Moved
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
    Some(Altered {
        change: Change {
            before: Some(before.address(old)),
            after: Some(after.address(new)),
            grounds,
            ..change(kind)
        },
        before: Some(Arc::clone(old)),
        after: Some(Arc::clone(new)),
    })
}

/// What a file says to others apart from what it declares: its names for them and its place among
/// the modules.
#[derive(PartialEq)]
struct Offers<'f> {
    imports: Vec<Offered<'f>>,
    children: &'f [ChildModule],
    conditions: &'f [Condition],
}

/// A name that a file passes on, wherever in it that is said.
#[derive(PartialEq)]
struct Offered<'f> {
    name: Option<&'f str>,
    path: &'f NamePath,
    everything: bool,
    conditions: &'f [Condition],
}

impl<'f> Offered<'f> {
    fn of(import: &'f Import) -> Self {
        Self {
            name: import.name.as_deref(),
            path: &import.path,
            everything: import.everything,
            conditions: &import.conditions,
        }
    }
}

/// The changes of a file that are of no definition of it.
fn outside_definitions<R: GraphReader + ?Sized>(
    before: &Evaluation<'_, R>,
    after: &Evaluation<'_, R>,
    old: &FileRow,
    new: &FileRow,
) -> Result<Vec<Altered>, EngineError> {
    let facts = (
        before.lookups.facts(&old.file)?,
        after.lookups.facts(&new.file)?,
    );
    let (Some(old_facts), Some(new_facts)) = facts else {
        return Ok(Vec::new());
    };
    let mut changes = Vec::new();
    let path = &new.file.path;
    if offers(&old_facts, &old.file) != offers(&new_facts, &new.file) {
        changes.push(Altered::of_file(ChangeKind::Configuration, path.clone()));
    }
    if runs(&old_facts) != runs(&new_facts) {
        changes.push(Altered::of_file(ChangeKind::Body, path.clone()));
    }
    Ok(changes)
}

fn offers<'f>(facts: &'f FileFacts, file: &'f SourceFile) -> Offers<'f> {
    let exported = facts.imports.iter().filter(|import| import.exported);
    Offers {
        imports: exported.map(Offered::of).collect(),
        children: &facts.children,
        conditions: &file.conditions,
    }
}

/// What the code of a file outside every definition uses. An import is no use by itself.
fn runs(facts: &FileFacts) -> Vec<(&str, ReferenceRole, &Target)> {
    facts
        .references
        .iter()
        .filter(|one| one.source.is_none() && one.role != ReferenceRole::Import)
        .map(|one| (one.name.as_str(), one.role, &one.target))
        .collect()
}

/// The definitions of the old state whose users cannot find them where they were.
pub(crate) fn elsewhere(all: &[Altered]) -> BTreeSet<SymbolId> {
    all.iter()
        .filter(|altered| altered.is_elsewhere())
        .filter_map(|altered| altered.before.as_ref())
        .map(|row| row.id())
        .collect()
}
