//! The way from a name to what it leads to, with all that weakens it.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_code_model::evidence::{Step, StepKind};
use yw_code_model::facts::Condition;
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

    /// Whether every step is stated and leaves no other place where the name could lead, and nothing
    /// was unknown.
    pub fn is_firm(&self) -> bool {
        self.gaps.is_empty() && self.steps.iter().all(is_firm)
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

/// Whether a step is stated and leaves no other place where it could lead.
pub(crate) fn is_firm(step: &Step) -> bool {
    let stated = match step.origin {
        Origin::Declared => true,
        Origin::Inferred | Origin::Assumed => false,
    };
    let leaves_no_choice = match step.what {
        StepKind::SameFile
        | StepKind::Import
        | StepKind::SameModule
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
        StepKind::Glob | StepKind::Ambient | StepKind::Other => false,
    };
    stated && leaves_no_choice
}

/// A declaration and the way to it.
#[derive(Debug, Clone)]
pub(crate) struct Lead {
    pub row: Arc<DeclarationRow>,
    pub trail: Trail,
}

/// Something that a name leads to and the graph does not hold, or something that is not known.
#[derive(Debug, Clone)]
pub(crate) struct Missing {
    pub gap: Gap,
    /// What it leads to in a package whose code is not here.
    pub outside: Option<OutsideTarget>,
}

/// Where a name leads. What is missing beside a find could be what is meant as well.
#[derive(Debug, Clone, Default)]
pub(crate) struct Leads {
    pub found: Vec<Lead>,
    pub missing: Vec<Missing>,
    /// Whether the name is that of a module, which is no definition.
    pub is_module: bool,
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
        self.found.is_empty() && self.missing.is_empty() && !self.is_module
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
        self.is_module |= other.is_module;
    }

    /// The same leads at the end of a way.
    #[must_use]
    pub fn behind(mut self, way: &Trail) -> Self {
        for lead in &mut self.found {
            lead.trail = way.clone().then(std::mem::take(&mut lead.trail));
        }
        self
    }

    /// The same leads, where each way says that nothing chooses between them when there are several.
    /// What goes on from one of them is then no surer than the choice.
    #[must_use]
    pub fn in_doubt(mut self, at: &Spot) -> Self {
        if let Some(reason) = self.choice() {
            for lead in &mut self.found {
                lead.trail.gaps.push(at.gap(reason, None));
            }
        }
        self
    }

    /// Leaves one way to each declaration: the one that the least weakens.
    pub fn merge(&mut self) {
        let mut merged: Vec<Lead> = Vec::new();
        for lead in self.found.drain(..) {
            match merged
                .iter_mut()
                .find(|kept| kept.row.id() == lead.row.id())
            {
                None => merged.push(lead),
                Some(kept) if lead.trail.weakness() < kept.trail.weakness() => *kept = lead,
                Some(_) => {}
            }
        }
        self.found = merged;
    }

    /// Why several finds are several. None when there is at most one.
    pub fn choice(&self) -> Option<GapReason> {
        if self.found.len() < 2 {
            return None;
        }
        let conditions: BTreeSet<&BTreeSet<Condition>> = self
            .found
            .iter()
            .map(|lead| &lead.trail.conditions)
            .filter(|conditions| !conditions.is_empty())
            .collect();
        if conditions.len() == self.found.len() {
            Some(GapReason::Conditional)
        } else {
            Some(GapReason::SeveralTargets)
        }
    }
}
