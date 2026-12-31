//! What a part of the text may have changed by the time that it was run, and the attributes of the
//! object of a method while checks speak of them.

use std::collections::HashSet;
use std::ops::Range;

use tree_sitter::Node;
use yw_code_model::terms::{Term, TermKind};

use super::super::outline::Kind;
use super::super::terms;
use super::super::written::is_part_written;
use super::Reader;
use super::flow::Closer;
use super::names::Meaning;
use crate::parts::checks::{Check, Checks};
use crate::parts::scopes::Reach;

/// An attribute of the object of a method that the method checks.
#[derive(Debug, Clone)]
pub(super) struct Held<'t> {
    /// The object and the attribute as they stand in the text.
    place: &'t str,
    /// The type that the class gives it.
    term: Term,
    /// Whether a check of it was reached. Before that nothing is told of it apart from its class.
    is_checked: bool,
}

/// What a part of the text gives other values.
#[derive(Debug, Clone, Default)]
pub(super) struct Changed<'t> {
    names: HashSet<&'t str>,
    /// Whether other code may run in it, which may change any attribute of the object of the method.
    runs_code: bool,
}

impl<'t> Changed<'t> {
    /// Whether something else may be held there now: by a variable, or by an attribute of the object,
    /// whose name goes with that of the object.
    fn takes(&self, name: &str) -> bool {
        self.names.contains(name) || self.runs_code && name.contains('.')
    }

    pub(super) fn is_empty(&self) -> bool {
        self.names.is_empty() && !self.runs_code
    }

    pub(super) fn add(&mut self, other: Self) {
        self.names.extend(other.names);
        self.runs_code |= other.runs_code;
    }

    /// Drops the checks that speak of a value which is no longer there.
    pub(super) fn drop_from(&self, checks: &mut Vec<Check<'t>>) {
        checks.retain(|check| !self.takes(check.name));
    }

    pub(super) fn left_of(&self, mut checks: Checks<'t>) -> Checks<'t> {
        self.drop_from(&mut checks.when_true);
        self.drop_from(&mut checks.when_false);
        checks
    }
}

impl<'t> Reader<'t, '_> {
    /// The block that a change here belongs to. A comprehension has only the names that it goes
    /// through: whatever else is given a value in it is a name of what is around it.
    fn changed_block(&self) -> Option<usize> {
        let mut around = self.blocks.iter().rev();
        let block = around.find(|block| {
            let own = self.outline.block(**block);
            own.is_none_or(|own| own.kind != Kind::Comprehension)
        });
        block.copied()
    }

    /// Whether other code may run in a part of the present function.
    fn runs_code_in(&self, range: Range<usize>) -> bool {
        let mut around = self.blocks.iter().rev();
        // The body of a class runs where the class stands.
        let block = around.find(|block| {
            let own = self.outline.block(**block);
            own.is_none_or(|own| !matches!(own.kind, Kind::Comprehension | Kind::Class))
        });
        block.is_some_and(|block| {
            let mut runs = self.outline.runs_in(*block, range);
            runs.any(|run| {
                let looks = run.looks;
                !looks.is_some_and(|name| matches!(self.meaning(name, run.at), Meaning::Builtin))
            })
        })
    }

    /// What a part of the present function changes.
    pub(super) fn changed_in(&self, range: Range<usize>) -> Changed<'t> {
        let Some(block) = self.changed_block() else {
            return Changed::default();
        };
        Changed {
            runs_code: self.runs_code_in(range.clone()),
            names: self.outline.changed_in(block, range),
        }
    }

    /// Doubts everything that may be given a value in a part of the text.
    pub(super) fn widen(&mut self, range: Range<usize>) {
        if !self.scopes.is_deep() {
            let changed = self.changed_in(range);
            self.widen_changed(&changed);
        }
    }

    pub(super) fn widen_changed(&mut self, changed: &Changed<'t>) {
        if self.scopes.is_deep() {
            return;
        }
        if changed.runs_code {
            self.forget_checks();
        }
        for name in &changed.names {
            if self.scopes.knows(name) {
                self.scopes.widen(name);
            }
        }
    }

    /// Begins a method: the attributes of its object that it checks are what their class gives them.
    /// They are there before any way parts, so that what a check on one way says ends with it.
    pub(super) fn hold_checked(&mut self, method: usize) {
        let checked = self.outline.block(method).map(|own| own.checked.clone());
        let mut held = Vec::new();
        for (place, node) in checked.unwrap_or_default() {
            let (Some(object), Some(attribute)) = (
                node.child_by_field_name("object"),
                node.child_by_field_name("attribute"),
            ) else {
                continue;
            };
            let this = terms::stated(TermKind::This, self.source.span(object));
            let name = self.source.text(attribute);
            let term = terms::member(this, name, self.source.span(node));
            held.push(Held {
                place,
                term,
                is_checked: false,
            });
        }
        if let Some(frame) = self.frames.last_mut() {
            frame.held = held;
        }
        self.hold_anew();
    }

    /// Gives every attribute that is followed the type that the class gives it, in the block that
    /// begins here.
    pub(super) fn hold_anew(&mut self) {
        let held = self.frames.last().into_iter().flat_map(|own| &own.held);
        for own in held {
            self.scopes.bind(own.place, Some(own.term.clone()));
        }
    }

    /// Begins a target that is written to the left of what runs before it: no check that was made
    /// before still speaks of what is read in it.
    pub(super) fn read_behind(&mut self, target: Node<'t>) {
        self.scopes.open(Reach::Block);
        self.hold_anew();
        self.closers.push((target.id(), Closer::Target));
    }

    /// The same for the target of an assignment.
    pub(super) fn reach_target(&mut self, target: Node<'t>, assignment: Node<'t>) {
        let value = assignment.child_by_field_name("right");
        if is_part_written(target)
            && value.is_some_and(|value| self.runs_code_in(value.byte_range()))
        {
            self.read_behind(target);
        }
    }

    /// Whether an attribute of the object is followed from here on.
    pub(super) fn check_reaches(&mut self, place: &str) -> bool {
        let held = self.frames.last_mut();
        let held = held.and_then(|own| own.held.iter_mut().find(|own| own.place == place));
        held.is_some_and(|own| {
            own.is_checked = true;
            true
        })
    }

    pub(super) fn is_checked(&self, place: &str) -> bool {
        let frame = self.frames.last();
        frame.is_some_and(|own| {
            let mut held = own.held.iter();
            held.any(|own| own.place == place && own.is_checked)
        })
    }

    /// Other code may have run, which this file need not show: each attribute of the object is again no
    /// more than what its class gives it.
    pub(super) fn forget_checks(&mut self) {
        let held = self.frames.last().into_iter().flat_map(|own| &own.held);
        for own in held.filter(|own| own.is_checked) {
            if self.scopes.get(own.place) != Some(&own.term) {
                self.scopes.assign(own.place, own.term.clone());
            }
        }
    }
}
