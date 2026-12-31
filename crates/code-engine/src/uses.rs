//! Who uses a definition.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::evidence::Confidence;
use yw_code_model::gaps::GapReason;
use yw_code_model::names::RelativePath;
use yw_code_model::reader::{
    DeclarationRow, GraphReader, ReferenceId, ReferenceRow, Resolution, SymbolId,
};

use crate::engine::{Engine, Hidden, Unresolved, Use, Uses};
use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::hidden::{is_unread, unknown_words};
use crate::modules::share_modules;
use crate::places::relation;
use crate::wanted::Wanted;

/// The most files that are told of as holding a name where no reference covers it.
const MOST_HIDDEN: usize = 100;

/// How many places are read at once where all of them are.
pub(crate) const AT_ONCE: usize = 1000;

/// Places that may use a definition, in their order.
#[derive(Default)]
struct Places {
    rows: BTreeMap<ReferenceId, Place>,
    /// Behind which of them there may be ones that are not here.
    horizon: Option<ReferenceId>,
}

pub(crate) struct Place {
    row: ReferenceRow,
    /// Whether a build says that it leads to the definition.
    is_bound: bool,
}

/// What a place is to a definition that it may use.
pub(crate) enum Judged {
    Use(Use, Confidence),
    /// It is not known where it leads.
    Unknown(Unresolved),
    Elsewhere,
}

impl<R: GraphReader + ?Sized> Engine<'_, R> {
    pub(crate) fn users(
        &self,
        symbol: SymbolId,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Uses, EngineError> {
        let most = most.max(1);
        let target = self
            .question()
            .lookups
            .declaration(symbol)?
            .ok_or(EngineError::NoSuchDeclaration)?;
        let mut uses = Uses::default();
        if after.is_none() {
            uses.hidden = self.hidden(&target)?;
        }
        let places = self.places_of(&target, after, most)?;
        let mut rest = places.rows.len();
        for (id, place) in places.rows.into_iter().take(most) {
            match self.judge(place, &target) {
                Ok(judged) => uses.sort_in(judged),
                Err(EngineError::Stopped(reason)) => {
                    uses.stopped = Some(reason);
                    uses.next = uses.next.or(after);
                    return Ok(uses);
                }
                Err(error) => return Err(error),
            }
            uses.next = Some(id);
            rest -= 1;
        }
        if rest == 0 && places.horizon.is_none() {
            uses.next = None;
        } else if uses.next.is_none() {
            uses.next = places.horizon;
        }
        Ok(uses)
    }

    /// Every place that may use a definition, in the order of the files and of the places in them.
    pub(crate) fn all_places(
        &self,
        target: &Arc<DeclarationRow>,
    ) -> Result<Vec<Place>, EngineError> {
        let mut all: Vec<Place> = Vec::new();
        let mut after = None;
        loop {
            let places = self.places_of(target, after, AT_ONCE)?;
            all.extend(places.rows.into_values());
            after = places.horizon;
            if after.is_none() {
                break;
            }
        }
        all.retain(|place| place.may_lead_to(target));
        all.sort_by(|one, other| one.position().cmp(&other.position()));
        Ok(all)
    }

    /// What a place is to the definition that it may use.
    pub(crate) fn judge(&self, place: Place, to: &DeclarationRow) -> Result<Judged, EngineError> {
        if !place.may_lead_to(to) {
            return Ok(Judged::Elsewhere);
        }
        let reference = place.row;
        let resolution = self.target_of(reference.id())?;
        let target = resolution
            .targets
            .iter()
            .find(|target| target.symbol == to.id());
        Ok(if let Some(target) = target {
            Judged::Use(
                Use {
                    relation: relation(reference.reference.role, to, target.confidence),
                    reference,
                    evidence: target.evidence.clone(),
                    gaps: resolution.gaps,
                },
                target.confidence,
            )
        } else if leaves_open(&resolution) {
            Judged::Unknown(Unresolved {
                reference,
                gaps: resolution.gaps,
            })
        } else {
            Judged::Elsewhere
        })
    }

    /// The references that are written with a name of the definition, and those that builds bind to
    /// it under whatever name.
    fn places_of(
        &self,
        target: &Arc<DeclarationRow>,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Places, EngineError> {
        let mut places = Places::default();
        let question = self.question();
        for name in self.names_in_use(target)? {
            let page = question.lookups.references_named(&name, after, most)?;
            if page.more {
                places.ends_behind(page.rows.last().map(ReferenceRow::id));
            }
            for row in page.rows {
                places.rows.entry(row.id()).or_insert(Place {
                    row,
                    is_bound: false,
                });
            }
        }
        let page = question.lookups.bindings_to(target.id(), after, most)?;
        if page.more {
            places.ends_behind(page.rows.last().map(|binding| binding.reference));
        }
        for binding in page.rows {
            if let Some(place) = places.rows.get_mut(&binding.reference) {
                place.is_bound = true;
            } else if let Some(row) = question.lookups.reference(binding.reference)? {
                let place = Place {
                    row,
                    is_bound: true,
                };
                places.rows.insert(binding.reference, place);
            }
        }
        if let Some(horizon) = places.horizon {
            places.rows.retain(|id, _| *id <= horizon);
        }
        Ok(places)
    }

    /// The names under which code may use a definition: its own, and those that imports give it, or
    /// give to something of which it is not known what it is.
    pub(crate) fn names_in_use(
        &self,
        target: &DeclarationRow,
    ) -> Result<BTreeSet<String>, EngineError> {
        let own = target.declaration.name.clone();
        let mut names = BTreeSet::from([own.clone()]);
        // A member has no other name than its own.
        if target.declaration.container.is_some() {
            return Ok(names);
        }
        let mut waiting = vec![own];
        while let Some(name) = waiting.pop() {
            for alias in self.question().lookups.aliases(&name)?.iter() {
                // With everything of a module no declaration gets another name.
                let other = alias.import.name.as_ref();
                let Some(other) = other.filter(|_| !alias.import.everything) else {
                    continue;
                };
                if names.contains(other) {
                    continue;
                }
                let at = Spot {
                    file: Arc::clone(&alias.file),
                    site: alias.import.site,
                };
                let leads = self
                    .question()
                    .lead(&alias.import.path, &at, Wanted::Anything)?;
                let is_it = leads.found.iter().any(|lead| lead.row.id() == target.id());
                if is_it || (leads.found.is_empty() && !leads.missing.is_empty()) {
                    names.insert(other.clone());
                    waiting.push(other.clone());
                }
            }
        }
        Ok(names)
    }

    pub(crate) fn hidden(&self, target: &DeclarationRow) -> Result<Hidden, EngineError> {
        let question = self.question();
        let page = question
            .lookups
            .mentions(&target.declaration.name, MOST_HIDDEN)?;
        let mut hidden = Hidden {
            files: Vec::new(),
            unread: Vec::new(),
            more: page.more,
            unknown: unknown_words(&question.lookups)?,
        };
        for path in page.rows {
            let file = question.lookups.file(&path)?;
            let Some(row) = file else {
                continue;
            };
            if is_unread(&row.file) {
                hidden.unread.push(path);
            } else if share_modules(&row.file.language, &target.file.language) {
                hidden.files.push(path);
            }
        }
        Ok(hidden)
    }
}

impl Places {
    /// Says that a page ended at a reference with more behind it.
    fn ends_behind(&mut self, last: Option<ReferenceId>) {
        self.horizon = match (self.horizon, last) {
            (Some(known), Some(last)) => Some(known.min(last)),
            (known, last) => known.or(last),
        };
    }
}

impl Place {
    fn position(&self) -> (&RelativePath, u32) {
        (&self.row.file.path, self.row.reference.site.span.start)
    }

    /// Whether the place can mean the definition at all: code of one language names nothing of
    /// another one, and a field is not what a call means.
    fn may_lead_to(&self, target: &DeclarationRow) -> bool {
        self.is_bound
            || (share_modules(&self.row.file.language, &target.file.language)
                && Wanted::by(&self.row).may_mean(target))
    }
}

impl Uses {
    /// Puts a place where it belongs. One that leads elsewhere belongs nowhere.
    fn sort_in(&mut self, judged: Judged) {
        match judged {
            Judged::Use(one, Confidence::Proven) => self.proven.push(one),
            Judged::Use(one, Confidence::Observed | Confidence::Possible) => {
                self.possible.push(one);
            }
            Judged::Unknown(one) => self.unresolved.push(one),
            Judged::Elsewhere => {}
        }
    }
}

/// Whether a reference may still lead to something that none of its targets is.
pub(crate) fn leaves_open(resolution: &Resolution) -> bool {
    let leads_here = !resolution.targets.is_empty();
    let leads_out = !resolution.outside.is_empty();
    resolution.gaps.iter().any(|gap| match gap.reason {
        // Those that disagree each name what they mean.
        GapReason::ConflictingEvidence => false,
        // It is known where the name does not lead.
        GapReason::MemberNotHere => false,
        GapReason::SeveralTargets | GapReason::Conditional | GapReason::NotStated => !leads_here,
        GapReason::ExternalPackage => !leads_out,
        GapReason::UnknownLanguage
        | GapReason::GrammarError
        | GapReason::FileTooLarge
        | GapReason::TooManyFacts
        | GapReason::TermTooLarge
        | GapReason::MacroCall
        | GapReason::DynamicName
        | GapReason::DynamicRegistration
        | GapReason::UnknownReceiver
        | GapReason::UnresolvedName
        | GapReason::TypeCycle
        | GapReason::NoSemanticIndex
        | GapReason::AdapterMissing
        | GapReason::AdapterFailed
        | GapReason::AdapterSilent
        | GapReason::VersionUnknown
        | GapReason::BaseMoved
        | GapReason::NoSnapshot
        | GapReason::TextUnavailable
        | GapReason::Restricted
        | GapReason::OperationsUnread
        | GapReason::NamesUnread
        | GapReason::Other => true,
    })
}
