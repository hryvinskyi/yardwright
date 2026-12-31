//! Which code may name a member that a type keeps to itself or to a part of the program.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use yw_code_model::facts::{Declaration, DeclarationKind, FileModule, SupertypeRole, Visibility};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Language;
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::members::too_large;
use crate::modules::{declared_here, segments};
use crate::packages::joined;
use crate::shadows::Member;
use crate::trail::{Lead, Leads, Missing};
use crate::wanted::{Wanted, is_contract, is_type};

/// The method that PHP runs for a new object.
const CONSTRUCTOR: &str = "__construct";

/// How the classes of one family stand to each other.
const FAMILY: [SupertypeRole; 2] = [SupertypeRole::Mixes, SupertypeRole::Extends];

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// Whether the code at a place may name a member that a type has by itself or takes in as its
    /// own. A language that only asks people to leave such a member alone runs the code all the same.
    pub(super) fn may_name(
        &self,
        member: &DeclarationRow,
        owner: &Arc<DeclarationRow>,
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
                || is_contract(owner.declaration.kind)
                || self.stands_in_module_of(member, at)?);
        }
        if *language == Language::php() {
            let Some(place) = self.class_around(at)? else {
                return Ok(false);
            };
            return Ok(self.shares_a_class(&place, owner, visibility)?
                || (visibility == Visibility::Package
                    && self.stands_under_the_first(&place, member, owner)?));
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

    /// Whether a class has what this type keeps: the class itself, one that takes it in or is taken in
    /// by it, and for what is kept to a family also one above or below.
    fn shares_a_class(
        &self,
        place: &Arc<DeclarationRow>,
        owner: &Arc<DeclarationRow>,
        visibility: Visibility,
    ) -> Result<bool, EngineError> {
        let roles: &[SupertypeRole] = match visibility {
            Visibility::Private => &[SupertypeRole::Mixes],
            Visibility::Package | Visibility::Public => &FAMILY,
        };
        Ok(self.takes_over(place, owner, roles)? || self.takes_over(owner, place, roles)?)
    }

    /// Whether a class stands under one that has the same member before this type replaced it. Such a
    /// member belongs to the family of the first class that declares it. A constant and a constructor
    /// are those of the class alone which states them.
    fn stands_under_the_first(
        &self,
        place: &Arc<DeclarationRow>,
        member: &DeclarationRow,
        owner: &Arc<DeclarationRow>,
    ) -> Result<bool, EngineError> {
        let own = &member.declaration;
        if own.kind == DeclarationKind::Constant || own.name == CONSTRUCTOR {
            return Ok(false);
        }
        let mut seen = BTreeSet::from([owner.id()]);
        let mut waiting: VecDeque<_> = self.extended_by(owner)?.into();
        while let Some(row) = waiting.pop_front() {
            if !seen.insert(row.id()) {
                continue;
            }
            if !self.takes_a_step() {
                return Ok(false);
            }
            let replaced =
                self.with_its_mixins(&row, |one| one.name == own.name && one.kind == own.kind)?;
            let is_shared = |one: &Arc<DeclarationRow>| !is_private(one);
            if replaced.iter().any(is_shared) && self.takes_over(place, &row, &FAMILY)? {
                return Ok(true);
            }
            waiting.extend(self.extended_by(&row)?);
        }
        Ok(false)
    }

    /// The private member that the class around a place has for itself. In PHP the code of a class
    /// finds it before what a class below declares under the name, whichever of them the object is of.
    pub(super) fn private_of_the_place(
        &self,
        row: &Arc<DeclarationRow>,
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<Option<Vec<Lead>>, EngineError> {
        if row.file.language != Language::php() {
            return Ok(None);
        }
        let Some(place) = self
            .class_around(at)?
            .filter(|place| place.id() != row.id())
        else {
            return Ok(None);
        };
        let kind = match sought.wanted {
            Wanted::Field | Wanted::Value => DeclarationKind::Field,
            Wanted::Called
            | Wanted::CalledMember
            | Wanted::Type
            | Wanted::Holder
            | Wanted::Macro
            | Wanted::Anything => DeclarationKind::Method,
        };
        if !sought.wanted.admits(kind) {
            return Ok(None);
        }
        let mut own =
            self.with_its_mixins(&place, |one| one.name == sought.name && one.kind == kind)?;
        own.retain(is_private);
        if own.is_empty() || !self.takes_over(row, &place, &[SupertypeRole::Extends])? {
            return Ok(None);
        }
        Ok(Some(own.into_iter().map(declared_here).collect()))
    }

    /// Puts beside a private member that is taken of the called class of PHP those that the classes
    /// below have under its name. The program looks in the class that was called, and finds the private
    /// one only where none of them has another.
    pub(super) fn beside_a_private_one(
        &self,
        leads: &mut Leads,
        row: &Arc<DeclarationRow>,
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<(), EngineError> {
        if row.file.language != Language::php() {
            return Ok(());
        }
        let private = leads.found.iter().find(|lead| is_private(&lead.row));
        let Some(kind) = private.map(|lead| lead.row.declaration.kind) else {
            return Ok(());
        };
        let is_one = |one: &Declaration| one.name == sought.name && one.kind == kind;
        let mut seen = BTreeSet::from([row.id()]);
        let mut waiting = VecDeque::from([Arc::clone(row)]);
        while let Some(above) = waiting.pop_front() {
            if !self.takes_a_step() {
                leads.missing.push(too_large(at));
                break;
            }
            for below in self.directly_below(&above)? {
                let Some(below) = below.row else {
                    let gap = at.gap(GapReason::UnresolvedName, Some(sought.name.to_owned()));
                    leads.missing.push(Missing::of(gap));
                    continue;
                };
                if seen.insert(below.id()) {
                    let own = self.with_its_mixins(&below, is_one)?;
                    leads.found.extend(own.into_iter().map(declared_here));
                    waiting.push_back(below);
                }
            }
        }
        Ok(())
    }

    /// The members of one sort that a class declares itself, or else those that it takes in, whoever
    /// may name them.
    fn with_its_mixins(
        &self,
        row: &Arc<DeclarationRow>,
        is_one: impl Fn(&Declaration) -> bool,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let mut seen = BTreeSet::new();
        let mut waiting = VecDeque::from([Arc::clone(row)]);
        while let Some(row) = waiting.pop_front() {
            if !seen.insert(row.id()) || !self.takes_a_step() {
                continue;
            }
            let own = self.lookups.members(&row, &is_one)?;
            if !own.is_empty() {
                return Ok(own);
            }
            let above = self.above(&row, &[SupertypeRole::Mixes])?;
            waiting.extend(above.found.into_iter().map(|lead| lead.row));
        }
        Ok(Vec::new())
    }

    fn extended_by(&self, row: &DeclarationRow) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let above = self.above(row, &[SupertypeRole::Extends])?;
        Ok(above.found.into_iter().map(|lead| lead.row).collect())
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

fn is_private(row: &Arc<DeclarationRow>) -> bool {
    row.declaration.visibility == Visibility::Private
}
