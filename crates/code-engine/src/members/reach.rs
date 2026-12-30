//! Which code may name a member that a type keeps to itself or to a part of the program.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use yw_code_model::facts::{FileModule, SupertypeRole, Visibility};
use yw_code_model::names::Language;
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::modules::segments;
use crate::packages::joined;
use crate::wanted::{is_contract, is_type};

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// Whether the code at a place may name a member that a type has by itself. A language that only
    /// asks people to leave such a member alone runs the code all the same.
    pub(super) fn may_name(
        &self,
        member: &DeclarationRow,
        holder: &Arc<DeclarationRow>,
        at: &Spot,
    ) -> Result<bool, EngineError> {
        let visibility = member.declaration.visibility;
        if visibility == Visibility::Public {
            return Ok(true);
        }
        let language = &member.file.language;
        if *language == Language::rust() {
            // Of what is wider than a module it is not told how far it reaches, and whoever sees a
            // contract sees all of it.
            return Ok(visibility == Visibility::Package
                || is_contract(holder.declaration.kind)
                || self.stands_in_module_of(member, at)?);
        }
        if *language == Language::php() {
            return self.stands_in_class_of(holder, visibility, at);
        }
        Ok(true)
    }

    /// Whether a place stands in the module of a declaration or in one inside it.
    fn stands_in_module_of(&self, member: &DeclarationRow, at: &Spot) -> Result<bool, EngineError> {
        let own = joined(&at.file.module, &self.modules_inside(at)?);
        let kept_in = joined(&member.file.module, &member.declaration.module);
        let is_one_kind = matches!(
            (&own, &kept_in),
            (FileModule::Tree(_), FileModule::Tree(_))
                | (FileModule::Named(_), FileModule::Named(_))
        );
        Ok(is_one_kind && segments(&own).starts_with(segments(&kept_in)))
    }

    /// Whether a place stands in a class that has what this type keeps: the class itself, one that
    /// takes it in or is taken in by it, and for what is kept to a family also one above or below.
    fn stands_in_class_of(
        &self,
        holder: &Arc<DeclarationRow>,
        visibility: Visibility,
        at: &Spot,
    ) -> Result<bool, EngineError> {
        let Some(place) = self.class_around(at)? else {
            return Ok(false);
        };
        let roles: &[SupertypeRole] = match visibility {
            Visibility::Private => &[SupertypeRole::Mixes],
            Visibility::Package | Visibility::Public => {
                &[SupertypeRole::Mixes, SupertypeRole::Extends]
            }
        };
        Ok(self.takes_over(&place, holder, roles)? || self.takes_over(holder, &place, roles)?)
    }

    /// The type whose text holds a place.
    fn class_around(&self, at: &Spot) -> Result<Option<Arc<DeclarationRow>>, EngineError> {
        let Some(skeleton) = self.lookups.skeleton(&at.file)? else {
            return Ok(None);
        };
        let around = skeleton
            .declarations
            .iter()
            .filter(|one| is_type(one.kind) && one.extent.holds(at.site.span))
            .min_by_key(|one| one.extent.len());
        let Some(around) = around else {
            return Ok(None);
        };
        self.lookups.declaration(SymbolId {
            file: at.file.id,
            local: around.id,
        })
    }

    /// Whether a type is another one or surely takes over its members in one of these roles.
    fn takes_over(
        &self,
        row: &Arc<DeclarationRow>,
        other: &DeclarationRow,
        roles: &[SupertypeRole],
    ) -> Result<bool, EngineError> {
        let mut seen = BTreeSet::new();
        let mut waiting = VecDeque::from([Arc::clone(row)]);
        while let Some(row) = waiting.pop_front() {
            if row.id() == other.id() {
                return Ok(true);
            }
            if !seen.insert(row.id()) {
                continue;
            }
            if !self.takes_a_step() {
                return Ok(false);
            }
            let above = self.above(&row, roles)?;
            waiting.extend(above.found.into_iter().map(|lead| lead.row));
        }
        Ok(false)
    }
}
