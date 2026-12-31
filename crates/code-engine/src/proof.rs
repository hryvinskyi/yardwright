//! What of all that was found is proven, and what builds say to it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::evidence::{Confidence, Evidence};
use yw_code_model::facts::{Condition, Import, ReferenceRole, Target};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::reader::{
    Binding, BindingSource, BindingTarget, DeclarationRow, GraphReader, Moved, OutsideTarget,
    ReferenceId, ReferenceRow, Resolution, ResolvedTarget, SymbolId,
};
use yw_code_model::terms::Origin;

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::modules::{Followed, offers_by_code};
use crate::packages::name_of;
use crate::trail::{Lead, Leads, Missing, Trail};
use crate::using::Taken;
use crate::values::Setting;
use crate::wanted::Wanted;

/// How many of several names a gap tells.
const MOST_TOLD: usize = 5;

/// Everything that a reference leads to by the text alone, all ways to one declaration together.
struct Stated {
    ways: BTreeMap<SymbolId, Ways>,
    missing: Vec<Missing>,
    gaps: Vec<Gap>,
    /// Whether the text proves its only target.
    is_proven: bool,
}

/// All ways to one declaration.
struct Ways {
    first: Lead,
    /// What says so, each way once.
    evidence: Vec<Evidence>,
}

/// What builds and programs outside say of a reference.
#[derive(Default)]
struct Word {
    targets: BTreeMap<SymbolId, (Arc<DeclarationRow>, Vec<Evidence>)>,
    /// The declarations of other packages, each once with every version that is told of its package.
    outside: Vec<OutsideTarget>,
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// Where a reference leads.
    pub fn resolve(&self, row: &ReferenceRow) -> Result<Resolution, EngineError> {
        let leads = self.leads_of(row)?;
        let place = conditions_of(row);
        let stated = self.stated(leads, &Spot::of_reference(row), &place)?;
        let word = self.word(row)?;
        let is_silent = word.targets.is_empty() && word.outside.is_empty();
        Ok(match self.lookups.moved(row)? {
            // What the text proves needs no word of another state.
            Some(_) if stated.is_proven => by_the_text(row.id(), stated),
            Some(moved) => by_a_moved_word(row, stated, word, &moved),
            None if is_silent => by_the_text(row.id(), stated),
            None => by_the_builds(row, stated, word),
        })
    }

    /// Where a reference leads by the text. What is called, and what a class extends, is what the
    /// name stands for at that moment; whoever only names a declaration means the declaration.
    pub fn leads_of(&self, row: &ReferenceRow) -> Result<Leads, EngineError> {
        let mut leads = self.leads_by_name(row)?;
        if names_a_type(row.reference.role) {
            // What a type may hold beside its members is not all known, and a type can be there too.
            for missing in &mut leads.missing {
                if missing.gap.reason == GapReason::MemberNotHere {
                    missing.gap.reason = GapReason::UnresolvedName;
                }
            }
        }
        match row.reference.role {
            ReferenceRole::Call | ReferenceRole::Supertype => {
                for lead in &mut leads.found {
                    lead.trail.by_name_of(&lead.row);
                }
            }
            ReferenceRole::Type
            | ReferenceRole::Value
            | ReferenceRole::Field
            | ReferenceRole::Import
            | ReferenceRole::Macro => {}
        }
        Ok(leads)
    }

    fn leads_by_name(&self, row: &ReferenceRow) -> Result<Leads, EngineError> {
        let at = Spot::of_reference(row);
        let wanted = Wanted::by(row);
        if row.reference.role == ReferenceRole::Import {
            let imports = self.lookups.imports(&row.file)?;
            let is_stated_here = |import: &&Import| {
                import.everything && import.name.is_some() && import.site == row.reference.site
            };
            if let Some(import) = imports.iter().find(is_stated_here) {
                return self.whole(import, &at, &mut Followed::default());
            }
        }
        match &row.reference.target {
            Target::Path(path) => self.lead(path, &at, wanted),
            Target::Member { receiver, name } => {
                if names_a_type(row.reference.role)
                    && offers_by_code(&row.file.language)
                    && let Some(leads) = self.type_behind(receiver, (name, wanted), &at)?
                {
                    return Ok(leads);
                }
                let setting = Setting {
                    at: at.clone(),
                    inside: row.source(),
                    this: None,
                    given: None,
                    own: true,
                };
                let taken = Taken {
                    receiver,
                    name,
                    wanted,
                    origin: Origin::Declared,
                };
                let mut all = Leads::default();
                for member in self.member_of(taken, &setting, &at)? {
                    all.join(member.leads);
                }
                Ok(all)
            }
            Target::Dynamic => {
                let gap = at.gap(GapReason::DynamicName, None);
                Ok(Leads::lacking(Missing::of(gap)))
            }
        }
    }

    /// Holds what was found to the rules of proof. The text proves a target when it is the only
    /// one, nothing was unknown, every way to it is stated firmly, and no way needs a condition of
    /// compilation that the place does not stand under itself. Whatever breaks one of these is told
    /// as a gap, so that nothing is only possible without a reason.
    fn stated(
        &self,
        leads: Leads,
        at: &Spot,
        place: &BTreeSet<Condition>,
    ) -> Result<Stated, EngineError> {
        let choice = distinct(&leads).choice();
        let mut gaps: Vec<Gap> = leads.missing.iter().map(|one| one.gap.clone()).collect();
        gaps.extend(leads.found.iter().flat_map(|lead| lead.trail.doubts()));
        if let Some(reason) = choice {
            gaps.push(at.gap(reason, Some(told(&leads.found))));
        }
        let beyond: BTreeSet<&Condition> = leads
            .found
            .iter()
            .flat_map(|lead| lead.trail.conditions_beyond(place))
            .collect();
        if !beyond.is_empty() && choice != Some(GapReason::Conditional) {
            let conditions: Vec<&str> = beyond.iter().map(|one| one.as_str()).collect();
            gaps.push(at.gap(GapReason::Conditional, Some(conditions.join(", "))));
        }
        let mut ways: BTreeMap<SymbolId, Ways> = BTreeMap::new();
        for lead in leads.found {
            let chain = self.chain(&lead.trail.steps, &[&at.file, &lead.row.file])?;
            let known = ways.entry(lead.row.id()).or_insert_with(|| Ways {
                first: lead,
                evidence: Vec::new(),
            });
            for one in chain {
                if !known.evidence.contains(&one) {
                    known.evidence.push(one);
                }
            }
        }
        let is_proven = ways.len() == 1 && gaps.is_empty();
        Ok(Stated {
            ways,
            missing: leads.missing,
            gaps,
            is_proven,
        })
    }

    /// What builds and programs outside say. Builds that share one index say one thing once, and a
    /// target that the snapshot does not hold is none.
    fn word(&self, reference: &ReferenceRow) -> Result<Word, EngineError> {
        let mut word = Word::default();
        let mut heard = BTreeSet::new();
        for binding in self.lookups.bindings(reference)? {
            if !heard.insert((witness(&binding), binding.target.clone())) {
                continue;
            }
            let evidence_of_it = binding.evidence();
            let target = match binding.target {
                BindingTarget::Here(target) => target,
                BindingTarget::Outside(outside) => {
                    word.add_outside(outside);
                    continue;
                }
            };
            let Some(row) = self.lookups.declaration(target)? else {
                continue;
            };
            let (_, evidence) = word
                .targets
                .entry(target)
                .or_insert_with(|| (row, Vec::new()));
            evidence.push(evidence_of_it);
        }
        Ok(word)
    }
}

impl Word {
    /// Takes in a declaration of another package. The version of a package says nothing of where a
    /// name leads, so that another one is no other declaration.
    fn add_outside(&mut self, target: OutsideTarget) {
        let is_it = |known: &&mut OutsideTarget| {
            known.ecosystem == target.ecosystem
                && known.package == target.package
                && known.module == target.module
                && known.name == target.name
        };
        let Some(known) = self.outside.iter_mut().find(is_it) else {
            self.outside.push(target);
            self.outside.sort();
            return;
        };
        known.versions.extend(target.versions);
        known.versions.sort();
        known.versions.dedup();
    }
}

/// Whether a reference stands where only a type can.
const fn names_a_type(role: ReferenceRole) -> bool {
    match role {
        ReferenceRole::Type | ReferenceRole::Supertype => true,
        ReferenceRole::Call
        | ReferenceRole::Value
        | ReferenceRole::Field
        | ReferenceRole::Import
        | ReferenceRole::Macro => false,
    }
}

/// Whose word a binding is: the index for builds, whichever of them it was made for.
fn witness(binding: &Binding) -> String {
    match &binding.source {
        BindingSource::Build { artifact, .. } => artifact.to_string(),
        BindingSource::Adapter { program, local: _ } => {
            format!("{} {}", program.id(), program.version())
        }
    }
}

/// Everything that a place in the text stands under.
pub(crate) fn conditions_of(row: &ReferenceRow) -> BTreeSet<Condition> {
    row.reference
        .conditions
        .iter()
        .chain(&row.file.conditions)
        .cloned()
        .collect()
}

/// The finds with one way to each.
fn distinct(leads: &Leads) -> Leads {
    let mut leads = leads.clone();
    leads.merge();
    leads
}

/// The declarations among which nothing chooses, in words.
fn told(found: &[Lead]) -> String {
    let names: BTreeSet<String> = found
        .iter()
        .map(|lead| format!("{}#{}", lead.row.file.path, lead.row.qualified))
        .collect();
    let mut told: Vec<String> = names.iter().take(MOST_TOLD).cloned().collect();
    if names.len() > MOST_TOLD {
        told.push(format!("{} more", names.len() - MOST_TOLD));
    }
    told.join(", ")
}

fn by_the_text(reference: ReferenceId, stated: Stated) -> Resolution {
    let confidence = confidence(stated.is_proven);
    let targets = stated
        .ways
        .into_iter()
        .map(|(symbol, ways)| ResolvedTarget {
            symbol,
            confidence,
            evidence: ways.evidence,
        })
        .collect();
    let mut outside: Vec<_> = stated
        .missing
        .into_iter()
        .filter_map(|missing| missing.outside)
        .collect();
    outside.sort();
    outside.dedup();
    Resolution {
        reference,
        targets,
        outside,
        gaps: each_once(stated.gaps),
        used: BTreeSet::new(),
    }
}

/// A build read all of the code, so that its word stands before what the text alone leaves open.
/// What the text proves stands beside it, and then the two have to agree.
fn by_the_builds(row: &ReferenceRow, stated: Stated, word: Word) -> Resolution {
    let mut names: BTreeMap<SymbolId, Vec<Evidence>> = BTreeMap::new();
    let mut found = Vec::new();
    for (symbol, (row, evidence)) in word.targets {
        found.push(Lead {
            row,
            trail: Trail::default(),
        });
        names.insert(symbol, evidence);
    }
    for (symbol, ways) in stated.ways {
        if stated.is_proven && !names.contains_key(&symbol) {
            found.push(ways.first);
            names.insert(symbol, ways.evidence);
        } else if let Some(evidence) = names.get_mut(&symbol) {
            evidence.extend(ways.evidence);
        }
    }
    let agree = names.len() + word.outside.len() == 1;
    let at = Spot::of_reference(row);
    let mut told_of = told(&found);
    for outside in &word.outside {
        if !told_of.is_empty() {
            told_of.push_str(", ");
        }
        told_of.push_str(&name_of(outside));
    }
    Resolution {
        reference: row.id(),
        targets: names
            .into_iter()
            .map(|(symbol, evidence)| ResolvedTarget {
                symbol,
                confidence: confidence(agree),
                evidence,
            })
            .collect(),
        outside: word.outside,
        gaps: if agree {
            Vec::new()
        } else {
            vec![at.gap(GapReason::ConflictingEvidence, Some(told_of))]
        },
        used: BTreeSet::new(),
    }
}

/// What builds said of another state is a candidate beside those of the text, and proves nothing.
fn by_a_moved_word(row: &ReferenceRow, stated: Stated, word: Word, moved: &Moved) -> Resolution {
    let mut resolution = by_the_text(row.id(), stated);
    let mut reasons = Vec::new();
    if moved.ends {
        reasons.push(GapReason::NoSemanticIndex);
    }
    if !word.targets.is_empty() || !word.outside.is_empty() {
        reasons.push(GapReason::BaseMoved);
    }
    for (symbol, (_, evidence)) in word.targets {
        let known = resolution.targets.iter_mut();
        match known.into_iter().find(|target| target.symbol == symbol) {
            Some(known) => known.evidence.extend(evidence),
            None => resolution.targets.push(ResolvedTarget {
                symbol,
                confidence: Confidence::Possible,
                evidence,
            }),
        }
    }
    resolution.targets.sort_by_key(|target| target.symbol);
    resolution.outside.extend(word.outside);
    resolution.outside.sort();
    resolution.outside.dedup();
    let at = Spot::of_reference(row);
    let seen = format!("a build saw revision {}", moved.from);
    let gaps = reasons.into_iter();
    let gaps = gaps.map(|reason| at.gap(reason, Some(seen.clone())));
    resolution.gaps.extend(gaps);
    resolution
}

pub(crate) const fn confidence(is_proven: bool) -> Confidence {
    if is_proven {
        Confidence::Proven
    } else {
        Confidence::Possible
    }
}

/// The gaps without those that are told already.
pub(crate) fn each_once(gaps: Vec<Gap>) -> Vec<Gap> {
    let mut told: Vec<Gap> = Vec::new();
    for gap in gaps {
        if !told.contains(&gap) {
            told.push(gap);
        }
    }
    told
}
