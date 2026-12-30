//! One question while it is being answered.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use yw_code_model::answer::Address;
use yw_code_model::evidence::{Step, StepKind};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::place::Site;
use yw_code_model::reader::{Budget, DeclarationRow, GraphReader, ReferenceRow, SourceFile};
use yw_code_model::terms::Origin;

use crate::lookups::Lookups;
use crate::types::Asked;

/// How many types and calls one question may look at.
const MOST_STEPS: u32 = 256;

/// How deep the types of one question may lie in each other. A type that a file states is far less
/// deep; it is the results of functions, each stated by the next one, that reach it.
const DEEPEST: u32 = 64;

/// A place that states something.
#[derive(Debug, Clone)]
pub(crate) struct Spot {
    pub file: Arc<SourceFile>,
    pub site: Site,
}

impl Spot {
    pub fn of_declaration(row: &DeclarationRow) -> Self {
        Self {
            file: Arc::clone(&row.file),
            site: row.declaration.site,
        }
    }

    pub fn of_reference(row: &ReferenceRow) -> Self {
        Self {
            file: Arc::clone(&row.file),
            site: row.reference.site,
        }
    }

    /// Something that is not known here.
    pub fn gap(&self, reason: GapReason, detail: Option<String>) -> Gap {
        Gap {
            path: Some(self.file.path.clone()),
            site: Some(self.site),
            detail,
            ..Gap::new(reason)
        }
    }
}

/// Everything that one question knows while it is answered. Nothing of it outlives the question, so
/// that what the answer rests on is its own.
pub(crate) struct Evaluation<'a, R: ?Sized> {
    pub lookups: Lookups<'a, R>,
    left: Cell<u32>,
    depth: Cell<u32>,
    /// The declarations whose types are being found, the last one asked for last.
    pub asked: RefCell<Vec<Asked>>,
}

impl<'a, R: GraphReader + ?Sized> Evaluation<'a, R> {
    pub const fn new(reader: &'a R, budget: &'a dyn Budget) -> Self {
        Self {
            lookups: Lookups::new(reader, budget),
            left: Cell::new(MOST_STEPS),
            depth: Cell::new(0),
            asked: RefCell::new(Vec::new()),
        }
    }

    /// Takes one step of the question; false when it has none left.
    pub fn takes_a_step(&self) -> bool {
        let left = self.left.get();
        self.left.set(left.saturating_sub(1));
        left > 0
    }

    /// Goes one type deeper for as long as the work lasts; none when that would be too deep.
    pub fn deeper<T>(&self, work: impl FnOnce() -> T) -> Option<T> {
        let depth = self.depth.get();
        if depth >= DEEPEST {
            return None;
        }
        self.depth.set(depth + 1);
        let done = work();
        self.depth.set(depth);
        Some(done)
    }

    pub fn address(&self, row: &DeclarationRow) -> Address {
        Address {
            repository: self.lookups.version().repository.clone(),
            path: row.file.path.clone(),
            module: row.file.module.clone(),
            qualified: row.qualified.clone(),
            site: row.declaration.site,
            extent: row.declaration.extent,
            digest: row.file.content,
        }
    }

    pub fn step(
        &self,
        at: &Spot,
        what: StepKind,
        to: Option<&DeclarationRow>,
        origin: Origin,
    ) -> Step {
        Step {
            site: at.site,
            path: at.file.path.clone(),
            what,
            address: to.map(|row| self.address(row)),
            origin,
        }
    }
}
