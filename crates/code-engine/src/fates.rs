//! What became of the uses of a definition when the code changed.

mod unread;

pub(crate) use unread::{Names, Unread, needed_by, segments};

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::answer::ViewSide;
use yw_code_model::evidence::{Evidence, Step};
use yw_code_model::facts::{FileFacts, LocalId, ReferenceRole};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::RelativePath;
use yw_code_model::packages::Dependency;
use yw_code_model::reader::{DeclarationRow, GraphReader, ReferenceRow, SourceFile, SymbolId};

use crate::changes::Comparison;
use crate::error::EngineError;
use crate::packages::own_packages;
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
    unread: Unread<'f, 'v, R>,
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
            unread: Unread::between(before.home(), after.home()),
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
            None => {
                let names = (Names::of_reference(reference), Names::of_reference(&now));
                self.unread.on_the_way(&names.0, &names.1)?
            }
        };
        Ok(changed(if open.is_empty() {
            Fate::Broken
        } else {
            Fate::Open(self.after.all_signed(open))
        }))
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
                let unread = self.unread_for_another(user, joint, reference)?;
                abroad.lacking = self.after.all_signed(unread);
            }
            if abroad.lacking.is_empty() {
                Fate::Broken
            } else {
                Fate::Open(abroad.lacking)
            }
        })
    }

    /// What was not read between a use by another repository and the packages of this one that it
    /// names.
    fn unread_for_another(
        &self,
        user: &View<'_, R>,
        joint: &Joint,
        reference: &ReferenceRow,
    ) -> Result<Vec<Gap>, EngineError> {
        let own = own_packages(&user.packages, &reference.file.path);
        let names = Names::of_reference(reference);
        let mut gaps = Vec::new();
        for one in &joint.evidence {
            let Evidence::Manifest { package, .. } = one else {
                continue;
            };
            let mut all = self.before.packages.iter();
            // The new state does not have it any more when its manifest cannot be read.
            let Some(old) = all.find(|old| old.name == *package) else {
                continue;
            };
            let needed = own.iter().filter(|by| by.ecosystem == old.ecosystem);
            let needed = needed.flat_map(|by| &by.dependencies);
            let needed: Vec<&Dependency> = needed.filter(|one| one.name == old.name).collect();
            gaps.extend(self.unread.in_package(old, &needed, &names)?);
        }
        Ok(gaps)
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
