//! The way from a name to what it leads to, with all that weakens it.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_code_model::evidence::{Step, StepKind};
use yw_code_model::facts::{Condition, FileModule};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::reader::{DeclarationRow, OutsideTarget, SourceFile, SymbolId};
use yw_code_model::terms::Origin;

use crate::evaluation::Spot;

/// What was met on a way.
#[derive(Debug, Clone, Default)]
pub(crate) struct Trail {
    /// The steps, from the use to what it leads to.
    pub steps: Vec<Step>,
    /// The conditions of compilation under which the way is there.
    pub conditions: BTreeSet<Condition>,
    /// What was not known on it.
    pub gaps: Vec<Gap>,
}

impl Trail {
    /// The way that is only this step.
    pub fn of(step: Step) -> Self {
        Self {
            steps: vec![step],
            ..Self::default()
        }
    }

    /// The way that goes on with another one.
    #[must_use]
    pub fn then(mut self, next: Self) -> Self {
        self.steps.extend(next.steps);
        self.conditions.extend(next.conditions);
        self.gaps.extend(next.gaps);
        self
    }

    /// Goes through a file: what the files above it say of it holds for the way.
    pub fn through_file(&mut self, file: &SourceFile) {
        self.conditions.extend(file.conditions.iter().cloned());
    }

    /// Goes through a declaration and its file.
    pub fn through(&mut self, row: &DeclarationRow) {
        self.through_file(&row.file);
        self.conditions
            .extend(row.declaration.conditions.iter().cloned());
    }

    /// Relies on what the name of a declaration stands for while the program runs.
    pub fn by_name_of(&mut self, row: &DeclarationRow) {
        if row.declaration.rebound {
            let detail = Some(row.qualified.clone());
            let gap = Spot::of_declaration(row).gap(GapReason::DynamicRegistration, detail);
            self.gaps.push(gap);
        }
    }

    /// Whether every step is stated, and nothing was unknown.
    pub fn is_firm(&self) -> bool {
        self.gaps.is_empty() && self.steps.iter().all(is_firm)
    }

    /// Whether the way is firm and there under every condition.
    pub fn is_certain(&self) -> bool {
        self.is_firm() && self.conditions.is_empty()
    }

    /// Everything that leaves a doubt about the way: what was not known on it, and each step that no
    /// text states.
    pub fn doubts(&self) -> impl Iterator<Item = Gap> {
        let not_stated = self.steps.iter().filter(|step| !is_firm(step));
        let not_stated = not_stated.map(|step| Gap {
            path: Some(step.path.clone()),
            site: Some(step.site),
            ..Gap::new(GapReason::NotStated)
        });
        self.gaps.iter().cloned().chain(not_stated)
    }

    /// How little the way says; the least of two says more.
    ///
    /// The steps themselves decide between two that say as much, so that no order in which a graph
    /// gives its rows does.
    pub fn weakness(&self) -> (bool, usize, usize, &[Step]) {
        (
            !self.is_firm(),
            self.conditions.len(),
            self.steps.len(),
            &self.steps,
        )
    }

    /// The conditions of the way that a place does not stand under itself.
    pub fn conditions_beyond<'t>(&'t self, place: &BTreeSet<Condition>) -> Vec<&'t Condition> {
        self.conditions
            .iter()
            .filter(|one| !place.contains(one))
            .collect()
    }
}

/// Whether the text states a step. What else a name could mean at it is told by the gaps of the way.
pub(crate) const fn is_firm(step: &Step) -> bool {
    let is_declared = match step.origin {
        Origin::Declared => true,
        Origin::Inferred | Origin::Assumed => false,
    };
    let is_in_the_text = match step.what {
        StepKind::SameFile
        | StepKind::Import
        | StepKind::SameModule
        | StepKind::Glob
        | StepKind::Ambient
        | StepKind::Reexport
        | StepKind::Dependency
        | StepKind::Type
        | StepKind::Result
        | StepKind::Member
        | StepKind::Supertype
        | StepKind::Implementation
        | StepKind::Element
        | StepKind::Awaited
        | StepKind::Narrowed
        | StepKind::Argument
        | StepKind::Bound => true,
        StepKind::Other => false,
    };
    is_declared && is_in_the_text
}

/// A declaration and the way to it.
#[derive(Debug, Clone)]
pub(crate) struct Lead {
    pub row: Arc<DeclarationRow>,
    pub trail: Trail,
}

/// A module that a name leads to, and the way to it.
#[derive(Debug, Clone)]
pub(crate) struct ModuleLead {
    pub module: FileModule,
    pub trail: Trail,
}

impl ModuleLead {
    /// A module at the end of a way.
    pub fn to(module: FileModule) -> Self {
        Self {
            module,
            trail: Trail::default(),
        }
    }
}

/// Something that a name leads to and the graph does not hold, or something that is not known.
#[derive(Debug, Clone)]
pub(crate) struct Missing {
    pub gap: Gap,
    /// What it leads to in a package whose code is not here.
    pub outside: Option<OutsideTarget>,
    /// Whether a module surely has the name, since it takes in just that one, whatever it is.
    pub is_bound: bool,
}

impl Missing {
    /// Something that is not known, and not in another package either as far as anybody says.
    pub const fn of(gap: Gap) -> Self {
        Self {
            gap,
            outside: None,
            is_bound: false,
        }
    }

    /// Whether both are one and the same thing of a package. Of a package that no manifest lists only
    /// the name is known.
    pub fn is_the_same_as(&self, other: &Self) -> bool {
        self.gap.reason == GapReason::ExternalPackage
            && self.outside == other.outside
            && self.gap.detail == other.gap.detail
    }

    /// The same for a name that is taken of what is missing.
    #[must_use]
    pub fn with_member(mut self, name: &str) -> Self {
        if let Some(outside) = &mut self.outside {
            outside.name = format!("{}::{name}", outside.name);
        }
        self
    }
}

/// Where a name leads. What is missing beside a find could be what is meant as well.
#[derive(Debug, Clone, Default)]
pub(crate) struct Leads {
    pub found: Vec<Lead>,
    pub missing: Vec<Missing>,
    /// The modules that have the name. A module is no definition, but the way to those it holds.
    pub modules: Vec<ModuleLead>,
}

impl Leads {
    pub fn lacking(missing: Missing) -> Self {
        Self {
            missing: vec![missing],
            ..Self::default()
        }
    }

    /// Whether there is nothing to say of the name.
    pub fn is_silent(&self) -> bool {
        self.leads_nowhere() && self.missing.is_empty()
    }

    /// Whether neither a definition nor a module was found.
    pub const fn leads_nowhere(&self) -> bool {
        self.found.is_empty() && self.modules.is_empty()
    }

    fn trails(&self) -> impl Iterator<Item = &Trail> {
        let found = self.found.iter().map(|lead| &lead.trail);
        found.chain(self.modules.iter().map(|lead| &lead.trail))
    }

    pub fn trails_mut(&mut self) -> impl Iterator<Item = &mut Trail> {
        let found = self.found.iter_mut().map(|lead| &mut lead.trail);
        found.chain(self.modules.iter_mut().map(|lead| &mut lead.trail))
    }

    /// The way to one of the finds, with all that leaves a doubt whether it is the one.
    pub fn way_to(&self, id: SymbolId, at: &Spot) -> Option<Trail> {
        let lead = self.found.iter().find(|lead| lead.row.id() == id)?;
        let mut way = lead.trail.clone();
        way.gaps
            .extend(self.missing.iter().map(|missing| missing.gap.clone()));
        way.gaps
            .extend(self.choice().map(|reason| at.gap(reason, None)));
        Some(way)
    }

    /// Puts the leads of another way beside these.
    pub fn join(&mut self, other: Self) {
        self.found.extend(other.found);
        self.missing.extend(other.missing);
        self.modules.extend(other.modules);
    }

    /// The same leads at the end of a way.
    #[must_use]
    pub fn behind(mut self, way: &Trail) -> Self {
        for trail in self.trails_mut() {
            *trail = way.clone().then(std::mem::take(trail));
        }
        self
    }

    /// The same leads, where each way says that nothing chooses between them when there are several.
    /// What goes on from one of them is then no surer than the choice.
    #[must_use]
    pub fn in_doubt(mut self, at: &Spot) -> Self {
        if let Some(reason) = self.choice() {
            for trail in self.trails_mut() {
                trail.gaps.push(at.gap(reason, None));
            }
        }
        self
    }

    /// Leaves one way to each declaration and to each module: the one that the least weakens.
    pub fn merge(&mut self) {
        let is_one = |one: &Lead, other: &Lead| one.row.id() == other.row.id();
        self.found = surest(std::mem::take(&mut self.found), is_one, |lead| &lead.trail);
        let is_one = |one: &ModuleLead, other: &ModuleLead| one.module == other.module;
        let modules = std::mem::take(&mut self.modules);
        self.modules = surest(modules, is_one, |lead| &lead.trail);
    }

    /// Why several finds are several. None when there is at most one.
    pub fn choice(&self) -> Option<GapReason> {
        let many = self.found.len() + self.modules.len();
        if many < 2 {
            return None;
        }
        let conditions: BTreeSet<&BTreeSet<Condition>> = self
            .trails()
            .map(|trail| &trail.conditions)
            .filter(|conditions| !conditions.is_empty())
            .collect();
        if conditions.len() == many {
            Some(GapReason::Conditional)
        } else {
            Some(GapReason::SeveralTargets)
        }
    }
}

/// Each thing once, by the way that the least weakens.
fn surest<T>(all: Vec<T>, is_one: impl Fn(&T, &T) -> bool, trail: impl Fn(&T) -> &Trail) -> Vec<T> {
    let mut merged: Vec<T> = Vec::new();
    for one in all {
        match merged.iter_mut().find(|kept| is_one(kept, &one)) {
            None => merged.push(one),
            Some(kept) if trail(&one).weakness() < trail(kept).weakness() => *kept = one,
            Some(_) => {}
        }
    }
    merged
}
