//! Which of the fields and the methods of one name a member is.
//!
//! Where a language keeps the fields and the methods of a type in one space of names, the nearest of
//! them is the member, however it is taken. Two things stand in the way of that: the members that only
//! the type itself has are apart from those of its values, and what a method gives to a value stands
//! before what the classes of the value have.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use yw_code_model::facts::{Declaration, DeclarationKind, SupertypeRole};
use yw_code_model::names::Language;
use yw_code_model::reader::{DeclarationRow, GraphReader};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::linear::Order;
use crate::members::{start, too_large};
use crate::modules::{declared_here, share_names};
use crate::trail::{Lead, Leads};
use crate::types::container_of;
use crate::values::DeclaredType;
use crate::wanted::{Wanted, holds_a_value};

/// What a member is taken of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    /// A value of the type.
    Object,
    /// The type itself.
    Class,
}

impl Side {
    /// What has a member.
    pub const fn of(member: &Declaration) -> Self {
        if member.on_type {
            Self::Class
        } else {
            Self::Object
        }
    }
}

/// A member that is looked for.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Member<'q> {
    pub name: &'q str,
    pub wanted: Wanted,
    pub of: Side,
}

/// Where a field comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Made {
    /// The text of the type.
    Written,
    /// What every value goes through before anybody has it.
    AtStart,
    /// Another method, which may run or not.
    Later,
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// The members under a name that a type of a language with one space of names holds directly.
    pub fn in_one_space(
        &self,
        holder: &DeclarationRow,
        sought: Member<'_>,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let wanted = sought.wanted.in_one_space();
        let mut found = self.lookups.members(holder, |member| {
            member.name == sought.name && wanted.admits(member.kind)
        })?;
        if holder.file.language == Language::python() {
            // What is given to a value is on no class.
            if sought.of == Side::Class {
                let mut of_class = Vec::new();
                for member in found {
                    if self.made(&member)? == Made::Written {
                        of_class.push(member);
                    }
                }
                found = of_class;
            }
        } else {
            found.retain(|member| Side::of(&member.declaration) == sought.of);
        }
        Ok(found)
    }

    /// The nearest declaration of a member of a value or of a type.
    pub fn nearest_of(
        &self,
        of: &DeclaredType,
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        let mut leads = self.nearest(of, sought, at)?;
        if sought.of == Side::Object {
            self.beside_what_is_given(&mut leads, of, sought, at)?;
        }
        Ok(leads)
    }

    /// Puts beside what stands on a class the fields of its name that a value may have been given by a
    /// type further up: they are the value's own, and come before all that its classes have.
    pub fn beside_what_is_given(
        &self,
        leads: &mut Leads,
        of: &DeclaredType,
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<(), EngineError> {
        const ROLES: [SupertypeRole; 2] = [SupertypeRole::Mixes, SupertypeRole::Extends];
        let mut is_on_class = false;
        for lead in &leads.found {
            is_on_class |= share_names(&lead.row.file.language) && !self.is_given(&lead.row)?;
        }
        let is_field = |member: &Declaration| {
            member.kind == DeclarationKind::Field && member.name == sought.name && !member.on_type
        };
        if !is_on_class {
            return Ok(());
        }
        // Most names are of methods only, and the walk up is spared for them.
        let named = self
            .lookups
            .named(sought.name, |row| is_field(&row.declaration))?;
        if named.rows.is_empty() && !named.cut {
            return Ok(());
        }
        let (is_ordered, types) = match self.order_of(&of.row)? {
            Order::Known(order) => (true, order),
            Order::Contradicted | Order::Open => (false, vec![start(&of.row)]),
        };
        let mut seen = BTreeSet::new();
        let mut waiting = VecDeque::from(types);
        while let Some(lead) = waiting.pop_front() {
            if !seen.insert(lead.row.id()) {
                continue;
            }
            if !self.takes_a_step() {
                leads.missing.push(too_large(at));
                break;
            }
            for field in self.lookups.members(&lead.row, is_field)? {
                if self.is_given(&field)? {
                    let field = declared_here(field);
                    leads.found.push(Lead {
                        row: field.row,
                        trail: lead.trail.clone().then(field.trail),
                    });
                }
            }
            if !is_ordered {
                let above = self.above(&lead.row, &ROLES)?;
                waiting.extend(above.behind(&lead.trail).found);
            }
        }
        Ok(())
    }

    /// Whether every value has a member of its own. The body of a class in Python gives its values
    /// nothing.
    fn is_given(&self, member: &DeclarationRow) -> Result<bool, EngineError> {
        let is_python = member.file.language == Language::python();
        Ok(member.declaration.kind == DeclarationKind::Field
            && (!is_python || self.made(member)? != Made::Written))
    }

    /// Whether a type is an object that a constant holds, which has no values besides itself: all its
    /// members are its own, and it extends nothing.
    pub fn is_an_object(&self, row: &DeclarationRow) -> Result<bool, EngineError> {
        let mut above = row.declaration.supertypes.iter();
        if above.any(|above| above.role == SupertypeRole::Extends) {
            return Ok(false);
        }
        let members = self.lookups.members(row, |_| true)?;
        let mut members = members.iter().map(|member| &member.declaration);
        Ok(members.len() > 0 && members.all(|member| member.on_type))
    }

    /// Whether all that was found under a name are fields that a value may not have: a method makes
    /// them that may not have run, or who calls one may find what the name stood for before.
    pub fn may_not_be_there(&self, found: &[Lead], wanted: Wanted) -> Result<bool, EngineError> {
        let is_called = matches!(wanted, Wanted::Called | Wanted::CalledMember);
        for Lead { row, .. } in found {
            let is_unsure =
                is_called && row.declaration.rebound && holds_a_value(row.declaration.kind);
            if !share_names(&row.file.language) || !(is_unsure || self.made(row)? == Made::Later) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn made(&self, field: &DeclarationRow) -> Result<Made, EngineError> {
        let holder =
            container_of(field).filter(|_| field.declaration.kind == DeclarationKind::Field);
        let holder = holder.map(|holder| self.lookups.declaration(holder));
        let Some(holder) = holder.transpose()?.flatten() else {
            return Ok(Made::Written);
        };
        let extent = field.declaration.extent;
        let makers = self.lookups.members(&holder, |member| {
            member.kind == DeclarationKind::Method && member.extent.holds(extent)
        })?;
        let constructor = if field.file.language == Language::python() {
            "__init__"
        } else {
            "constructor"
        };
        Ok(match makers.first() {
            None => Made::Written,
            Some(maker) if maker.declaration.name == constructor => Made::AtStart,
            Some(_) => Made::Later,
        })
    }
}
