//! What became of the uses of a definition when the code changed.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::answer::ViewSide;
use yw_code_model::evidence::{Evidence, Step};
use yw_code_model::facts::{FileFacts, LocalId, ModuleRef, NamePath, ReferenceRole};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::RelativePath;
use yw_code_model::packages::{Package, SourceRoot};
use yw_code_model::reader::{
    DeclarationRow, GapScope, GraphReader, ReferenceRow, SourceFile, SymbolId,
};

use crate::changes::Comparison;
use crate::error::EngineError;
use crate::moved::path_of;
use crate::packages::{longest_beginning, own_packages};
use crate::passages::Passed;
use crate::view::{Joint, View, place_unknown};
use crate::views::{HOME, Views};

/// What became of a use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Fate {
    /// It leads where it led, or nothing that changed stood on its way.
    Same,
    /// It leads elsewhere, or less surely, or is not there any more.
    Other,
    /// It leads nowhere.
    Broken,
    /// It leads to nothing that is known, and for these reasons there may be something all the same.
    Open(Vec<Gap>),
    /// It leads elsewhere or nowhere, and it is not known whether that is due to the change.
    Unknown,
}

/// Tells what became of a use of a definition.
pub(crate) type FateOf<'w> =
    dyn Fn(ViewSide, &DeclarationRow, &Joint) -> Result<Fate, EngineError> + 'w;

/// The two states between which uses are followed.
pub(crate) struct Fates<'f, 'v, R: GraphReader + ?Sized> {
    before: &'f View<'v, R>,
    after: &'f View<'v, R>,
    /// The new state with the other repositories beside it.
    all: &'f Views<'v, R>,
    comparison: &'f Comparison,
    counted: RefCell<BTreeMap<FileOfState, Option<Arc<Counted>>>>,
}

type FileOfState = (ViewSide, RelativePath);

/// What a file makes several times of one name in one definition.
type Repeated = (Option<LocalId>, ReferenceRole, String);

/// The references of a file, those that differ by nothing but their place counted.
struct Counted {
    facts: Arc<FileFacts>,
    numbers: BTreeMap<LocalId, usize>,
    places: BTreeMap<Repeated, Vec<usize>>,
}

impl Counted {
    fn of(facts: Arc<FileFacts>) -> Self {
        let mut numbers = BTreeMap::new();
        let mut places: BTreeMap<Repeated, Vec<usize>> = BTreeMap::new();
        for (place, one) in facts.references.iter().enumerate() {
            let alike = places
                .entry((one.source, one.role, one.name.clone()))
                .or_default();
            numbers.insert(one.id, alike.len());
            alike.push(place);
        }
        Self {
            facts,
            numbers,
            places,
        }
    }
}

impl<'f, 'v, R: GraphReader + ?Sized> Fates<'f, 'v, R> {
    pub const fn new(
        (before, after): (&'f Views<'v, R>, &'f Views<'v, R>),
        comparison: &'f Comparison,
    ) -> Self {
        Self {
            before: before.home(),
            after: after.home(),
            all: after,
            comparison,
            counted: RefCell::new(BTreeMap::new()),
        }
    }

    /// What became of a use that the old state has. It is looked for only where the change can have
    /// done something to it: the definition is not where it was, or the use came to it through
    /// something that is closed.
    pub fn of(
        &self,
        side: ViewSide,
        target: &DeclarationRow,
        joint: &Joint,
    ) -> Result<Fate, EngineError> {
        let (ViewSide::Before, Some(reference)) = (side, &joint.reference) else {
            return Ok(Fate::Same);
        };
        if joint.member != HOME {
            return self.of_another(target, joint, reference);
        }
        let user = &reference.file.path;
        let is_gone = self.comparison.gone.contains(&target.id());
        let passed = self.comparison.closed.passed(&joint.evidence, user);
        let changed = |fate| match passed {
            Passed::Unknown if !is_gone => Fate::Unknown,
            Passed::Unknown | Passed::Through | Passed::Beside => fate,
        };
        if passed == Passed::Beside && !is_gone {
            return Ok(Fate::Same);
        }
        let Some(now) = self.use_after(reference)? else {
            return Ok(changed(Fate::Other));
        };
        let own = self.counterpart(target)?;
        let resolution = self.after.engine.target_of(now.id())?;
        let mut leads_nowhere = resolution.outside.is_empty();
        for found in &resolution.targets {
            let row = self
                .after
                .engine
                .question()
                .lookups
                .declaration(found.symbol)?;
            let closed = &self.comparison.closed;
            if row.is_none_or(|row| closed.is_cut_off(found, &row.file.path, &now.file.path)) {
                continue;
            }
            if own == Some(found.symbol) && found.confidence <= joint.confidence {
                return Ok(Fate::Same);
            }
            leads_nowhere = false;
        }
        if !leads_nowhere {
            return Ok(changed(Fate::Other));
        }
        let mut open = resolution.gaps;
        open.retain(|gap| may_hide_a_target(gap.reason));
        if open.is_empty() {
            open = self.hidden_on_the_way(target, joint, user)?;
        }
        let open = match place_unknown(&now, &open) {
            Some(gap) => vec![gap],
            None => self.unread_on_the_way(joint, reference)?,
        };
        Ok(changed(if open.is_empty() {
            Fate::Broken
        } else {
            Fate::Open(self.after.all_signed(open))
        }))
    }

    /// What is not understood now of the manifests by which a use came to a definition: of the names
    /// on its way, each may go into a package.
    fn unread_on_the_way(
        &self,
        joint: &Joint,
        reference: &ReferenceRow,
    ) -> Result<Vec<Gap>, EngineError> {
        let states = (self.before, self.after);
        let mut gaps = BTreeSet::new();
        if let Some(path) = path_of(&reference.reference) {
            gaps.extend(unread_entries(states, &reference.file.path, path)?);
        }
        let lookups = &self.before.engine.question().lookups;
        for step in steps_of(joint) {
            let Some(row) = lookups.file(&step.path)? else {
                continue;
            };
            let Some(facts) = lookups.facts(&row.file)? else {
                continue;
            };
            let imports = facts.imports.iter().map(|one| (one.site, Some(&one.path)));
            let used = facts.references.iter().map(|one| (one.site, path_of(one)));
            for (_, path) in imports.chain(used).filter(|(site, _)| *site == step.site) {
                if let Some(path) = path {
                    gaps.extend(unread_entries(states, &step.path, path)?);
                }
            }
        }
        Ok(gaps.into_iter().collect())
    }

    /// Why the files that changed and through which a use came to a definition may hold more than is
    /// known of them. What the file of the use itself lacks says nothing of where its names lead.
    fn hidden_on_the_way(
        &self,
        target: &DeclarationRow,
        joint: &Joint,
        user: &RelativePath,
    ) -> Result<Vec<Gap>, EngineError> {
        let mut paths: BTreeSet<&RelativePath> = steps_of(joint)
            .flat_map(|step| {
                let led = step.address.as_ref().map(|address| &address.path);
                [&step.path].into_iter().chain(led)
            })
            .filter(|path| *path != user)
            .collect();
        paths.insert(&target.file.path);
        let lookups = &self.after.engine.question().lookups;
        let mut gaps = Vec::new();
        for path in paths {
            if let Some(now) = self.comparison.changed.get(path) {
                gaps.extend(lookups.hiding_gaps(Some(now.as_ref().unwrap_or(path)))?);
            }
        }
        Ok(gaps)
    }

    /// What became of a use by another repository, whose own code is the same before and after.
    fn of_another(
        &self,
        target: &DeclarationRow,
        joint: &Joint,
        reference: &ReferenceRow,
    ) -> Result<Fate, EngineError> {
        let user = self.all.member(joint.member);
        let resolution = user.engine.target_of(reference.id())?;
        let mut abroad = self.all.abroad(joint.member, reference, &resolution)?;
        let own = self.counterpart(target)?;
        let is_as_sure = abroad.reached.iter().any(|one| {
            one.member == HOME && Some(one.row.id()) == own && one.confidence <= joint.confidence
        });
        Ok(if is_as_sure {
            Fate::Same
        } else if !abroad.reached.is_empty() || !resolution.targets.is_empty() {
            Fate::Other
        } else {
            abroad.lacking.retain(|gap| may_hide_a_target(gap.reason));
            if abroad.lacking.is_empty() {
                // The other repository names a package of this one.
                for one in &joint.evidence {
                    if let Evidence::Manifest { package, .. } = one {
                        let mut own = self.after.packages.iter();
                        if let Some(own) = own.find(|own| own.name == *package) {
                            let unread = unread_in(self.after, &own.manifest)?;
                            abroad.lacking.extend(self.after.all_signed(unread));
                        }
                    }
                }
            }
            if abroad.lacking.is_empty() {
                Fate::Broken
            } else {
                Fate::Open(abroad.lacking)
            }
        })
    }

    /// The definition of the new state that a definition of the old one is.
    fn counterpart(&self, row: &DeclarationRow) -> Result<Option<SymbolId>, EngineError> {
        if let Some((_, new)) = self.comparison.pairing.pairs.get(&row.id()) {
            return Ok(Some(new.id()));
        }
        if self.comparison.changed.contains_key(&row.file.path) {
            return Ok(None);
        }
        // A file with the same bytes declares the same.
        let file = self.after.engine.question().lookups.file(&row.file.path)?;
        Ok(file.map(|new| SymbolId {
            file: new.file.id,
            local: row.declaration.id,
        }))
    }

    /// The same use after the change: the one that stands at the same count among those that its
    /// definition makes of the name. None when it is no longer there.
    fn use_after(&self, reference: &ReferenceRow) -> Result<Option<ReferenceRow>, EngineError> {
        let path = &reference.file.path;
        let changed = &self.comparison.changed;
        let new_path = match changed.get(path) {
            None => path,
            Some(Some(path)) => path,
            Some(None) => return Ok(None),
        };
        let Some(file) = self.after.engine.question().lookups.file(new_path)? else {
            return Ok(None);
        };
        let source = match reference.source() {
            None => None,
            // A file with the same bytes declares the same.
            Some(id) if !changed.contains_key(path) => Some(id.local),
            Some(id) => match self.comparison.pairing.pairs.get(&id) {
                Some((_, new)) if new.file.path == *new_path => Some(new.declaration.id),
                Some(_) | None => return Ok(None),
            },
        };
        let own = &reference.reference;
        let old = self.counted(self.before, &reference.file)?;
        let new = self.counted(self.after, &file.file)?;
        let (Some(old), Some(new)) = (old, new) else {
            return Ok(None);
        };
        let same = (source, own.role, own.name.clone());
        let place = old
            .numbers
            .get(&own.id)
            .and_then(|number| new.places.get(&same)?.get(*number));
        let found = place.and_then(|place| new.facts.references.get(*place));
        Ok(found.map(|found| ReferenceRow {
            file: Arc::clone(&file.file),
            reference: found.clone(),
        }))
    }

    fn counted(
        &self,
        view: &View<'_, R>,
        file: &SourceFile,
    ) -> Result<Option<Arc<Counted>>, EngineError> {
        let key = (view.side, file.path.clone());
        if let Some(known) = self.counted.borrow().get(&key) {
            return Ok(known.clone());
        }
        let facts = view.engine.question().lookups.facts(file)?;
        let counted = facts.map(|facts| Arc::new(Counted::of(facts)));
        self.counted.borrow_mut().insert(key, counted.clone());
        Ok(counted)
    }
}

/// Whether a name for which nothing was found may lead to something all the same: the code that would
/// say so was not seen, or what decides it is not known.
pub(crate) const fn may_hide_a_target(reason: GapReason) -> bool {
    match reason {
        // All that could hold the name was seen.
        GapReason::UnresolvedName | GapReason::MemberNotHere => false,
        // These weaken a way that was found.
        GapReason::SeveralTargets
        | GapReason::Conditional
        | GapReason::NotStated
        | GapReason::ConflictingEvidence => false,
        // The text says it without a build.
        GapReason::NoSemanticIndex | GapReason::BaseMoved => false,
        GapReason::UnknownLanguage
        | GapReason::GrammarError
        | GapReason::FileTooLarge
        | GapReason::TooManyFacts
        | GapReason::TermTooLarge
        | GapReason::MacroCall
        | GapReason::DynamicName
        | GapReason::DynamicRegistration
        | GapReason::UnknownReceiver
        | GapReason::ExternalPackage
        | GapReason::TypeCycle
        | GapReason::AdapterMissing
        | GapReason::AdapterFailed
        | GapReason::AdapterSilent
        | GapReason::VersionUnknown
        | GapReason::NoSnapshot
        | GapReason::TextUnavailable
        | GapReason::Restricted
        | GapReason::OperationsUnread
        | GapReason::NamesUnread
        | GapReason::Other => true,
    }
}

fn steps_of(joint: &Joint) -> impl Iterator<Item = &Step> {
    let steps = joint.evidence.iter().filter_map(|one| match one {
        Evidence::Declared { steps } => Some(steps),
        Evidence::Build { .. }
        | Evidence::Adapter { .. }
        | Evidence::Manifest { .. }
        | Evidence::Interface { .. }
        | Evidence::Coverage { .. }
        | Evidence::Name
        | Evidence::Other => None,
    });
    steps.flatten()
}

/// What is not understood in the new state of the manifests that say where a name in a file of the
/// old state leads. Nothing for a name that is not looked for by the name of a package or an alias.
pub(crate) fn unread_entries<R: GraphReader + ?Sized>(
    (before, after): (&View<'_, R>, &View<'_, R>),
    file: &RelativePath,
    path: &NamePath,
) -> Result<BTreeSet<Gap>, EngineError> {
    let own = own_packages(&before.packages, file);
    let own_roots = || own.iter().flat_map(|package| &package.roots);
    let mut gaps = BTreeSet::new();
    for candidate in &path.candidates {
        let mut segments = match &candidate.module {
            ModuleRef::Absolute(path) => path.clone(),
            ModuleRef::Package { name, path } => [name].into_iter().chain(path).cloned().collect(),
            // The place of the file says which these are, or the files that are in them.
            ModuleRef::Tree(_) | ModuleRef::Root(_) | ModuleRef::Named(_) => continue,
        };
        // Where a whole package is named, the name itself is the last part of its name.
        segments.push(candidate.name.clone());
        let begins_with = |root: &SourceRoot| {
            !root.prefix.is_empty() && segments.starts_with(root.prefix.as_slice())
        };
        let needed = own.iter().flat_map(|package| {
            let needed = package.dependencies.iter();
            needed.map(move |one| (&package.ecosystem, one))
        });
        let needed = needed
            .filter_map(|(of, one)| Some((longest_beginning(one, &segments)?, of, one)))
            .max_by_key(|(length, _, _)| *length);
        let itself = own.iter().copied().find(|package| {
            let mut offered = package.roots.iter().filter(|root| !root.reach.own_only);
            offered.any(begins_with)
        });
        let named: Option<&Package> = itself.or_else(|| {
            let (_, ecosystem, needed) = needed.as_ref()?;
            let local = needed.local.as_ref()?;
            let mut all = before.packages.iter();
            all.find(|one| one.directory == *local && one.ecosystem == **ecosystem)
        });
        if let Some(named) = named {
            let mut now = after.packages.iter();
            let now = now.find(|one| one.name == named.name && one.ecosystem == named.ecosystem);
            if let Some(now) = now {
                gaps.extend(unread_in(after, &now.manifest)?);
            }
        }
        let is_package = named.is_some() || needed.is_some();
        let is_alias = own_roots()
            .filter(|root| root.reach.own_only)
            .any(|root| begins_with(root) || (root.prefix.is_empty() && !is_package));
        if is_alias {
            gaps.extend(unread_aliases(after, file)?);
        }
    }
    Ok(gaps)
}

/// What is not understood of a manifest, but for what it says of the packages that it needs.
fn unread_in<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    manifest: &RelativePath,
) -> Result<Vec<Gap>, EngineError> {
    let scope = GapScope::File(manifest.clone());
    let mut gaps = view.engine.reader().gaps(scope, usize::MAX)?;
    gaps.retain(|gap| may_hide_a_target(gap.reason) && gap.reason != GapReason::VersionUnknown);
    Ok(gaps)
}

/// What is not understood of the files that give names to the modules around a file and declare no
/// package themselves.
fn unread_aliases<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    file: &RelativePath,
) -> Result<Vec<Gap>, EngineError> {
    let mut gaps = view.engine.reader().gaps(GapScope::Listed, usize::MAX)?;
    gaps.retain(|gap| {
        let is_one = |path: &RelativePath| {
            let mut packages = view.packages.iter();
            path.directory().holds(file) && packages.all(|package| package.manifest != *path)
        };
        gap.reason == GapReason::NamesUnread && gap.path.as_ref().is_some_and(is_one)
    });
    Ok(gaps)
}
