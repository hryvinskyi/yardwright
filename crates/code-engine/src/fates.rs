//! What became of the uses of a definition when the code changed.

mod attributed;
mod changed;
mod unread;

use attributed::Attributed;
use changed::Holder;
pub(crate) use changed::Lost;
pub(crate) use unread::{Names, Unread, needed_by, segments};

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::answer::ViewSide;
use yw_code_model::evidence::Evidence;
use yw_code_model::facts::{FileFacts, LocalId, ReferenceRole};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::RelativePath;
use yw_code_model::packages::Dependency;
use yw_code_model::reader::{
    DeclarationRow, GraphReader, OutsideTarget, ReferenceRow, Resolution, SourceFile, SymbolId,
};

use crate::changes::Comparison;
use crate::delta::Delta;
use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::packages::own_packages;
use crate::passages::Passed;
use crate::proof::each_once;
use crate::types::container_of;
use crate::view::{Joint, View, place_unknown};
use crate::views::{HOME, Views};

/// What became of a use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Fate {
    /// It leads where it led, or nothing that changed stood on its way.
    Same,
    /// It leads elsewhere, or less surely, or to what stands elsewhere now or in a block that changed, or is
    /// not there any more.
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
    attributed: OnceCell<Vec<Attributed>>,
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
        (comparison, delta): (&'f Comparison, &'f Delta),
    ) -> Self {
        Self {
            before: before.home(),
            after: after.home(),
            all: after,
            comparison,
            unread: Unread::between((before.home(), after.home()), delta),
            attributed: OnceCell::new(),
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
                // It leads to the same definition, which is not what it was for who uses it.
                return Ok(if is_gone { Fate::Other } else { Fate::Same });
            }
            leads_nowhere = false;
        }
        if !leads_nowhere {
            return Ok(changed(Fate::Other));
        }
        let mut open = resolution.gaps;
        open.retain(|gap| may_hide_a_target(gap.reason));
        let open = match place_unknown(&now, &open) {
            Some(gap) => vec![gap],
            None => {
                let names = (Names::of_reference(reference), Names::of_reference(&now));
                let mut open = self.unread.on_the_way(&names.0, &names.1)?;
                open.extend(self.may_hold(&self.lost(target)?)?);
                each_once(open)
            }
        };
        Ok(changed(if open.is_empty() {
            Fate::Broken
        } else {
            Fate::Open(self.after.all_signed(open))
        }))
    }

    /// What changed and may hold what is lost, though it was not seen there.
    fn may_hold(&self, lost: &Lost) -> Result<Vec<Gap>, EngineError> {
        let changed = &self.unread.changed;
        let attributed = match self.attributed.get() {
            Some(known) => known,
            None => {
                let after = self.after.engine.question();
                let pairing = &self.comparison.pairing;
                let all = attributed::in_changed_files(&after, changed, pairing)?;
                self.attributed.get_or_init(|| all)
            }
        };
        let mut gaps = changed.may_hold(lost)?;
        gaps.extend(attributed::may_give(attributed, lost, changed)?);
        Ok(gaps)
    }

    /// What a use loses that led to a definition of the old state.
    fn lost(&self, target: &DeclarationRow) -> Result<Lost, EngineError> {
        let mut own = Holder::default();
        if let Some(id) = container_of(target) {
            let holder = self.before.engine.question().lookups.declaration(id)?;
            let holder = holder.as_ref().map(|holder| &holder.declaration);
            own.names.extend(holder.map(|holder| holder.name.clone()));
            own.contract = holder.and_then(|holder| holder.contract.clone());
            // What gives the type its members now may call it by its new name.
            let new = self.comparison.pairing.pairs.get(&id).map(|(_, new)| new);
            own.names
                .extend(new.map(|new| new.declaration.name.clone()));
            own.now = new.map(|new| new.id());
        }
        Ok(Lost::of(target, own))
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
        let is_gone = self.comparison.gone.contains(&target.id());
        Ok(if is_as_sure && !is_gone {
            Fate::Same
        } else if !abroad.reached.is_empty() || !resolution.targets.is_empty() {
            Fate::Other
        } else {
            abroad.lacking.retain(|gap| may_hide_a_target(gap.reason));
            if abroad.lacking.is_empty() {
                let mut unread = self.unread_for_another(user, joint, reference, &resolution)?;
                unread.extend(self.may_hold(&self.lost(target)?)?);
                abroad.lacking = self.after.all_signed(each_once(unread));
            }
            if abroad.lacking.is_empty() {
                Fate::Broken
            } else {
                Fate::Open(abroad.lacking)
            }
        })
    }

    /// What was not read between a use by another repository and the packages of this one that it leads
    /// into. The use may not name the package itself, so that the way begins at what it is known to mean
    /// there.
    fn unread_for_another(
        &self,
        user: &View<'_, R>,
        joint: &Joint,
        reference: &ReferenceRow,
        resolution: &Resolution,
    ) -> Result<Vec<Gap>, EngineError> {
        let own = own_packages(&user.packages, &reference.file.path);
        let leads = user.engine.question().leads_of(reference)?;
        let stated = leads.missing.iter().filter_map(|one| one.outside.as_ref());
        let meant: BTreeSet<&OutsideTarget> = stated.chain(&resolution.outside).collect();
        let at = Spot::of_reference(reference);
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
            gaps.extend(self.unread.in_package(old, &needed, (&at, &meant))?);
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
