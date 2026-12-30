//! The blocks that give a type its members from outside its own text.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_code_model::evidence::StepKind;
use yw_code_model::gaps::GapReason;
use yw_code_model::reader::{DeclarationRow, GraphReader};
use yw_code_model::terms::{Origin, Term, TermKind};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::trail::{Leads, Missing, Trail};
use crate::values::{Given, Setting};
use crate::wanted::Wanted;

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// The blocks that may give a type its members, with a contract that they fulfil or without.
    pub fn blocks_of(
        &self,
        row: &DeclarationRow,
        fulfils: bool,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let mut blocks: Vec<Arc<DeclarationRow>> = Vec::new();
        for name in self.names_of(row)? {
            let found = self.lookups.implementations(&name, |block| {
                block.contract.is_some() == fulfils
                    && block
                        .target
                        .as_ref()
                        .is_some_and(|target| target.may_lead_to(&name))
            })?;
            for block in found {
                if blocks.iter().all(|known| known.id() != block.id()) {
                    blocks.push(block);
                }
            }
        }
        Ok(blocks)
    }

    /// Whether a block of a type is surely one for the arguments that the type was given.
    pub fn is_for(
        &self,
        block: &DeclarationRow,
        row: &DeclarationRow,
        given: Option<&Arc<Given>>,
    ) -> Result<bool, EngineError> {
        let arguments = arguments_of_block(block);
        let parameters = &row.declaration.generics;
        // Without names it is not known how many there are.
        if parameters.is_empty() {
            return Ok(true);
        }
        if arguments.len() != parameters.len() {
            let says_nothing = matches!(block.declaration.result.kind, TermKind::Unknown(_));
            return Ok(says_nothing);
        }
        let setting = Setting {
            at: Spot::of_declaration(block),
            inside: Some(block.id()),
            this: None,
            given: None,
            own: true,
        };
        let mut names = BTreeSet::new();
        for (position, argument) in arguments.iter().enumerate() {
            if let TermKind::Parameter { name, .. } = &argument.kind {
                if names.insert(name) {
                    continue;
                }
                return Ok(false);
            }
            let Some(given) = given else {
                return Ok(false);
            };
            let Some(own) = given.arguments.get(position) else {
                return Ok(false);
            };
            let own = self.evaluate(own, &given.setting)?;
            let wanted = self.evaluate(argument, &setting)?;
            if !self.are_the_same(&own, &wanted)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The way from a block to the type it gives members to; none when it is a block of another
    /// type.
    pub fn way_from_block(
        &self,
        row: &DeclarationRow,
        block: &DeclarationRow,
    ) -> Result<Option<Trail>, EngineError> {
        let Some(target) = &block.declaration.target else {
            return Ok(None);
        };
        let at = Spot::of_declaration(block);
        let leads = self.types_behind(self.lead(target, &at, Wanted::Type)?, &at)?;
        let Some(way) = leads.way_to(row.id(), &at) else {
            return Ok(None);
        };
        let step = self.step(&at, StepKind::Implementation, Some(block), Origin::Declared);
        let mut trail = Trail::of(step);
        trail.through(block);
        Ok(Some(trail.then(way)))
    }

    /// Why it is not known to which type a block gives its members; nothing when it is known.
    pub fn whose(&self, block: &DeclarationRow) -> Result<Vec<Missing>, EngineError> {
        let Some(target) = &block.declaration.target else {
            return Ok(Vec::new());
        };
        let leads = self.lead(target, &Spot::of_declaration(block), Wanted::Type)?;
        if !leads.found.is_empty() {
            return Ok(Vec::new());
        }
        let is_unknown = |one: &Missing| one.gap.reason != GapReason::ExternalPackage;
        Ok(leads.missing.into_iter().filter(is_unknown).collect())
    }

    /// The contracts that blocks fulfil for a type.
    pub fn contracts_given(&self, row: &DeclarationRow) -> Result<Leads, EngineError> {
        let mut all = Leads::default();
        for block in self.blocks_of(row, true)? {
            let (Some(contract), Some(way)) = (
                &block.declaration.contract,
                self.way_from_block(row, &block)?,
            ) else {
                continue;
            };
            let at = Spot::of_declaration(&block);
            let leads = self.lead(contract, &at, Wanted::Type)?;
            let leads = leads.in_doubt(&at).behind(&way);
            all.found.extend(leads.found);
            all.missing.extend(leads.missing);
        }
        Ok(all)
    }
}

/// What a block gives for the parameters of the type whose members it holds.
pub(crate) fn arguments_of_block(block: &DeclarationRow) -> &[Term] {
    if let TermKind::Named { arguments, .. } = &block.declaration.result.kind {
        arguments
    } else {
        &[]
    }
}
