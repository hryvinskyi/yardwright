//! One question while it is being answered.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use yw_code_model::answer::Address;
use yw_code_model::evidence::{Evidence, Step, StepKind};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::place::Site;
use yw_code_model::reader::{Budget, DeclarationRow, GraphReader, ReferenceRow, SourceFile};
use yw_code_model::terms::Origin;

use crate::error::EngineError;
use crate::lookups::Lookups;
use crate::memory::Memory;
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

/// Everything that one question knows while it is answered. Only what a graph said outlives it, and
/// what holds a type, in the memory of the graph, so that what the answer rests on is its own.
pub(crate) struct Evaluation<'a, R: ?Sized> {
    pub lookups: Lookups<'a, R>,
    left: Cell<u32>,
    depth: Cell<u32>,
    /// The declarations whose types are being found, the last one asked for last.
    pub asked: RefCell<Vec<Asked>>,
    /// Whether it may ask what holds a type. A question by which that is found out may not, or it would
    /// wait for itself.
    pub asks_for_holders: bool,
}

impl<'a, R: GraphReader + ?Sized> Evaluation<'a, R> {
    pub const fn new(reader: &'a R, budget: &'a dyn Budget, memory: Rc<Memory>) -> Self {
        Self {
            lookups: Lookups::new(reader, budget, memory),
            left: Cell::new(MOST_STEPS),
            depth: Cell::new(0),
            asked: RefCell::new(Vec::new()),
            asks_for_holders: true,
        }
    }

    /// A question of its own, with all of its steps, by which it is found out what holds a type.
    pub fn about_holders(&self) -> Self {
        Self {
            lookups: self.lookups.apart(),
            left: Cell::new(MOST_STEPS),
            depth: Cell::new(0),
            asked: RefCell::new(Vec::new()),
            asks_for_holders: false,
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

    /// What says so when a chain of steps leads somewhere. The code states it, unless a program outside
    /// gave the facts of a file that the chain goes through: then it is the word of that program.
    /// `ends` are the file that the chain begins in and the one it leads to.
    pub fn chain(
        &self,
        steps: &[Step],
        ends: &[&SourceFile],
    ) -> Result<Vec<Evidence>, EngineError> {
        let declared = || {
            vec![Evidence::Declared {
                steps: steps.to_vec(),
            }]
        };
        let programs = self.lookups.programs()?;
        if programs.is_empty() {
            return Ok(declared());
        }
        let mut languages: BTreeSet<Language> =
            ends.iter().map(|file| file.language.clone()).collect();
        let led = steps.iter().filter_map(|step| step.address.as_ref());
        let paths: BTreeSet<&RelativePath> = steps
            .iter()
            .map(|step| &step.path)
            .chain(led.map(|address| &address.path))
            .collect();
        for path in paths {
            let file = self.lookups.file(path)?;
            languages.extend(file.map(|row| row.file.language.clone()));
        }
        let version = self.lookups.version();
        let told: BTreeSet<Evidence> = languages
            .iter()
            .filter_map(|language| programs.get(language))
            .map(|program| Evidence::Adapter {
                id: program.id().clone(),
                version: program.version().to_owned(),
                revision: version.revision.clone(),
                local: version.layer.is_local(),
            })
            .collect();
        Ok(if told.is_empty() {
            declared()
        } else {
            told.into_iter().collect()
        })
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
