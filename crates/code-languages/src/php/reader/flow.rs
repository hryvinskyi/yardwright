//! The ways on which the program goes through the statements.

use std::ops::Range;

use tree_sitter::Node;
use yw_code_model::gaps::GapReason;
use yw_code_model::terms::TermKind;

use super::values::Value;
use super::{Gives, Reader, first_value, taken, taken_value, terms};
use crate::parts::checks::Checks;
use crate::parts::walk::Open;
use crate::php::outline::Change;
use crate::php::written::{is_inclusion, read_by_target, variable};

/// How many loops may lie in each other within a function until what the inner ones change is taken
/// from the outer ones.
const DEEPEST_LOOPS: usize = 64;

/// How often a function may lose sight of all its variables. After that it knows none any more.
pub(super) const MOST_LOSSES: usize = 64;

/// What ends with a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Opened {
    /// Ways meet of which each was seen.
    Fork,
    /// Ways meet of which one was seen, and the other does nothing.
    Maybe,
    /// A body ends that may run any number of times.
    Loop,
    /// The variables of a function are no longer seen.
    Function,
    /// A declaration ends.
    Held,
    Class,
    Generics,
    /// What a comment says of a statement holds no longer.
    Said,
    /// The arms of a `match` end.
    Match,
}

impl<'t> Reader<'t, '_> {
    /// Notes what ends when a node is left.
    pub(super) fn later(&mut self, node: Node<'t>, opened: Opened) {
        self.opened.push((node.id(), opened));
    }

    fn has_opened(&self, node: Node<'t>, opened: Opened) -> bool {
        self.opened.last() == Some(&(node.id(), opened))
    }

    /// Ends what a node has begun.
    pub(super) fn close(&mut self, node: Node<'t>, above: Option<&Open<'t, Gives<'t>>>) {
        if node.kind() == "else_if_clause"
            && let Some(above) = above
        {
            // What comes behind it is still on one of its ways.
            for (owner, _) in self.opened.iter_mut().rev() {
                if *owner != node.id() {
                    break;
                }
                *owner = above.node.id();
            }
            return;
        }
        while let Some((_, opened)) = self.opened.pop_if(|(owner, _)| *owner == node.id()) {
            match opened {
                Opened::Fork => self.scopes.join(),
                Opened::Maybe => {
                    self.scopes.branch();
                    self.scopes.join();
                }
                Opened::Loop => {
                    self.scopes.leave_loop();
                    if let Some(own) = self.functions.last_mut() {
                        own.loops = own.loops.saturating_sub(1);
                    }
                }
                Opened::Function => {
                    self.scopes.close();
                    self.functions.pop();
                }
                Opened::Held => {
                    self.held.pop();
                }
                Opened::Class => {
                    self.settle_properties();
                    self.classes.pop();
                }
                Opened::Generics => {
                    self.generics.pop();
                }
                Opened::Said => self.said.clear(),
                Opened::Match => {
                    self.matched.pop();
                }
            }
        }
    }

    fn fork(&mut self, node: Node<'t>, opened: Opened, checks: Checks<'t>, holds: bool) {
        self.scopes.fork();
        self.later(node, opened);
        self.branch(checks, holds);
    }

    /// The next way begins, on which a condition holds or does not.
    fn branch(&mut self, checks: Checks<'t>, holds: bool) {
        self.scopes.branch();
        self.apply(if holds {
            checks.when_true
        } else {
            checks.when_false
        });
    }

    fn enter_loop(&mut self, node: Node<'t>, changed: Range<usize>) {
        self.scopes.enter_loop();
        self.later(node, Opened::Loop);
        let Some(own) = self.functions.last_mut() else {
            return;
        };
        own.loops += 1;
        // The loops around a deeper one have changed all that it changes.
        if own.loops <= DEEPEST_LOOPS {
            self.doubt(changed);
        }
    }

    /// What a part of the text does to the variables of the present function.
    fn changed_in(&self, part: Range<usize>) -> Vec<Change<'t>> {
        let body = self.functions.last().and_then(|own| own.body);
        body.map(|own| own.changed_in(part)).unwrap_or_default()
    }

    /// Takes into account that a statement may have given its variables their values when one of its
    /// targets reads any of them.
    fn doubt_for_target(&mut self, target: Node<'t>, statement: Node<'t>) {
        let read = read_by_target(target, self.source);
        if read.is_empty() {
            return;
        }
        let changed = self.changed_in(statement.byte_range());
        let is_read = changed.iter().any(|change| match change {
            Change::One(name) => read.contains(name),
            Change::All => true,
        });
        if is_read {
            self.doubt(statement.byte_range());
        }
    }

    /// Takes into account that a part of the text may have run before the present place.
    fn doubt(&mut self, changed: Range<usize>) {
        for change in self.changed_in(changed) {
            match change {
                Change::One(name) => self.scopes.widen(name),
                Change::All => self.lose_all(),
            }
        }
    }

    /// Every variable may have another value now.
    pub(super) fn lose_all(&mut self) {
        let Some(own) = self.functions.last_mut() else {
            return;
        };
        own.losses += 1;
        if own.losses <= MOST_LOSSES {
            self.scopes.widen_all();
        }
    }

    /// Whether nothing that the text does to a variable tells what it is.
    pub(super) fn is_out_of_sight(&self, name: &str) -> bool {
        self.functions.last().is_none_or(|own| {
            own.losses > MOST_LOSSES || own.body.is_some_and(|body| body.is_shared(name))
        })
    }

    /// Says which way the program is on where a node begins.
    pub(super) fn reach(
        &mut self,
        node: Node<'t>,
        field: Option<&'t str>,
        above: &Open<'t, Gives<'t>>,
    ) {
        let around = above.node;
        match (around.kind(), field) {
            ("if_statement" | "else_if_clause", Some("body")) => {
                let checks = self.condition(above);
                self.fork(around, Opened::Fork, checks, true);
            }
            ("if_statement", Some("alternative")) => {
                let checks = self.last_condition(above);
                self.branch(checks, false);
            }
            // What the body changes reaches the condition too.
            ("while_statement", Some("condition")) | ("do_statement", Some("body")) => {
                self.enter_loop(around, around.byte_range());
            }
            ("while_statement", Some("body")) => {
                let checks = self.condition(above);
                self.apply(checks.when_true);
            }
            ("for_statement", Some("condition" | "update" | "body")) => {
                if !self.has_opened(around, Opened::Loop) {
                    self.enter_loop(around, node.start_byte()..around.end_byte());
                }
                if field == Some("update") {
                    // It runs after the body, and not before the first time.
                    self.fork(node, Opened::Maybe, Checks::default(), true);
                } else if field == Some("body") {
                    let conditions = above.parts.iter().rev();
                    let mut conditions = conditions.filter(|part| part.field == Some("condition"));
                    let last = conditions.next().and_then(|part| value_of(&part.gives));
                    let checks = last.map(|value| self.checks(value.clone()));
                    self.apply(checks.unwrap_or_default().when_true);
                }
            }
            // The object of a member is read when the variables before it have their values.
            ("assignment_expression" | "reference_assignment_expression", Some("left")) => {
                self.doubt_for_target(node, around);
            }
            ("foreach_statement", Some("body")) => self.go_through(above),
            ("foreach_statement", None) if !above.parts.is_empty() => {
                if !self.has_opened(around, Opened::Loop) {
                    self.enter_loop(around, node.start_byte()..around.end_byte());
                    self.targets.push((around.id(), node));
                    self.doubt_for_target(node, around);
                }
            }
            ("switch_statement", Some("body")) => {
                self.enter_loop(around, node.byte_range());
            }
            ("switch_block", _) => {
                self.fork(node, Opened::Maybe, Checks::default(), true);
            }
            ("match_expression", Some("body")) => {
                if !self.scopes.is_deep() {
                    self.doubt(node.byte_range());
                }
                let subject = above.gave("condition").and_then(value_of);
                self.matched.push(subject.and_then(truth_of));
                self.later(around, Opened::Match);
                self.scopes.fork();
                self.later(around, Opened::Fork);
            }
            ("match_block", _) => self.scopes.branch(),
            ("match_conditional_expression", Some("return_expression")) => {
                let arm = above.gave("conditional_expressions").and_then(value_of);
                let checks = arm.map(|value| self.checks(value.clone()));
                self.apply(checks.unwrap_or_default().when_true);
            }
            ("conditional_expression", Some("body")) => {
                let checks = self.condition(above);
                self.fork(around, Opened::Fork, checks, true);
            }
            ("conditional_expression", Some("alternative")) => {
                let checks = self.condition(above);
                if self.has_opened(around, Opened::Fork) {
                    self.branch(checks, false);
                } else {
                    self.fork(around, Opened::Fork, checks, false);
                }
            }
            ("binary_expression", Some("right")) => self.reach_right(above),
            ("augmented_assignment_expression", Some("right")) => {
                if self.operator(around) == "??=" {
                    self.fork(node, Opened::Maybe, Checks::default(), true);
                }
            }
            ("nullsafe_member_call_expression", Some("arguments")) => {
                self.fork(node, Opened::Maybe, Checks::default(), true);
            }
            ("try_statement", _) => self.reach_part_of_try(node, field, around),
            ("catch_clause", Some("body")) => self.catch(above),
            _ => {}
        }
    }

    fn reach_right(&mut self, above: &Open<'t, Gives<'t>>) {
        let around = above.node;
        let left = above.gave("left").and_then(value_of);
        match self.operator(around).to_ascii_lowercase().as_str() {
            "&&" | "and" => {
                let checks = left.map(|left| self.checks(left.clone()));
                self.fork(around, Opened::Fork, checks.unwrap_or_default(), true);
            }
            "||" | "or" => {
                let checks = left.map(|left| self.checks(left.clone()));
                self.fork(around, Opened::Fork, checks.unwrap_or_default(), false);
            }
            "??" => {
                let checks = left.map(|left| Checks::is_set(left.place, left.at));
                self.fork(around, Opened::Fork, checks.unwrap_or_default(), false);
            }
            _ => {}
        }
    }

    fn reach_part_of_try(&mut self, node: Node<'t>, field: Option<&str>, around: Node<'t>) {
        if field == Some("body") {
            self.fork(around, Opened::Fork, Checks::default(), true);
        } else if node.kind() == "catch_clause" {
            self.scopes.branch();
            // Any part of what was tried may have run.
            if let Some(tried) = around.child_by_field_name("body")
                && !self.scopes.is_deep()
            {
                self.doubt(tried.byte_range());
            }
        } else if node.kind() == "finally_clause" {
            self.close(around, None);
            // It runs whichever way was left, also when none goes on behind it.
            self.fork(node, Opened::Fork, Checks::default(), true);
            self.lose_all();
        }
    }

    fn catch(&mut self, above: &Open<'t, Gives<'t>>) {
        let Some(name) = above.node.child_by_field_name("name") else {
            return;
        };
        let term = match above.gave("type") {
            Some(Gives::Type(term)) => term.clone(),
            _ => terms::unknown(self.source.span(name)),
        };
        self.assign_to(name, term);
    }

    /// What the condition of a statement says.
    fn condition(&self, above: &Open<'t, Gives<'t>>) -> Checks<'t> {
        let value = above.gave("condition").and_then(value_of);
        value
            .map(|value| self.checks(value.clone()))
            .unwrap_or_default()
    }

    /// What the last condition of an `if` with its `elseif` says.
    fn last_condition(&self, above: &Open<'t, Gives<'t>>) -> Checks<'t> {
        let last = above.parts.iter().rev();
        let mut last = last.filter(|part| matches!(part.field, Some("condition" | "alternative")));
        let value = last.next().and_then(|part| value_of(&part.gives));
        value
            .map(|value| self.checks(value.clone()))
            .unwrap_or_default()
    }

    /// Gives the values of a collection to the variables of a `foreach`.
    fn go_through(&mut self, above: &Open<'t, Gives<'t>>) {
        let Some((_, target)) = self.targets.pop_if(|(owner, _)| *owner == above.node.id()) else {
            return;
        };
        let collection = above.parts.first().and_then(|part| value_of(&part.gives));
        let at = self.source.span(target);
        let element = collection.map_or_else(
            || terms::unknown(at),
            |own| terms::element(&own.term, own.at),
        );
        if target.kind() != "pair" {
            self.assign_to(target, element);
            return;
        }
        if let Some(key) = target.named_child(0) {
            self.assign_to(key, terms::unknown(self.source.span(key)));
        }
        if let Some(value) = target.named_child(1) {
            self.assign_to(value, element);
        }
    }

    /// Leaves a node that is a statement, or a part of one that says where the program goes.
    pub(super) fn leave_statement(
        &mut self,
        left: &mut Open<'t, Gives<'t>>,
        above: Option<&Open<'t, Gives<'t>>>,
    ) -> Option<Gives<'t>> {
        let node = left.node;
        match node.kind() {
            "if_statement" => {
                let has_other = left.parts.last().is_some_and(|part| {
                    part.field == Some("alternative") && part.node.kind() == "else_clause"
                });
                if !has_other && self.has_opened(node, Opened::Fork) {
                    let checks = self.last_condition(left);
                    self.branch(checks, false);
                }
                None
            }
            "else_if_clause" => taken(left, "condition"),
            // Only that it is there matters.
            "else_clause" => Gives::value(Value::unknown(self.source.span(node))),
            "foreach_statement" => {
                self.targets.pop_if(|(owner, _)| *owner == node.id());
                None
            }
            "return_statement" => {
                let at = self.source.span(node);
                let given = (!left.parts.is_empty()).then(|| first_value(left, self.source).term);
                if let Some(own) = self.functions.last_mut() {
                    own.returns(given.unwrap_or_else(|| terms::null(at)));
                }
                self.scopes.leave();
                None
            }
            "break_statement" | "continue_statement" | "goto_statement" | "exit_statement" => {
                self.scopes.leave();
                None
            }
            "unset_statement" => {
                let mut cursor = node.walk();
                let gone: Vec<_> = node.named_children(&mut cursor).collect();
                for own in gone {
                    if own.kind() == "variable_name" {
                        self.assign_to(own, terms::null(self.source.span(own)));
                    }
                }
                None
            }
            "global_declaration" => {
                let mut cursor = node.walk();
                let names: Vec<_> = node.named_children(&mut cursor).collect();
                for own in names {
                    self.assign_to(own, terms::unknown(self.source.span(own)));
                }
                None
            }
            "static_variable_declaration" => {
                if let Some(name) = node.child_by_field_name("name") {
                    self.assign_to(name, terms::unknown(self.source.span(name)));
                }
                None
            }
            "assignment_expression" | "reference_assignment_expression" => {
                let value = taken_value(left, "right", self.source);
                let target = node.child_by_field_name("left")?;
                Gives::value(self.assigned(target, value))
            }
            "augmented_assignment_expression" => {
                let value = self.augmented(left);
                let target = node.child_by_field_name("left")?;
                Gives::value(self.assigned(target, value))
            }
            "update_expression" => {
                let value = taken_value(left, "argument", self.source);
                let target = node.child_by_field_name("argument")?;
                let is_number = matches!(value.term.kind, TermKind::Builtin(_));
                let term = if is_number {
                    value.term
                } else {
                    terms::unknown(value.at)
                };
                if target.kind() == "variable_name" {
                    self.assign_to(target, term.clone());
                }
                Gives::value(Value::of(term, self.source.span(node)))
            }
            kind if is_inclusion(kind) => {
                let file = first_value(left, self.source);
                if !file.is_fixed {
                    self.gap(GapReason::DynamicName, file.at, None);
                }
                self.lose_all();
                None
            }
            "variable_name" => {
                if above.is_some_and(|above| self.is_target(left, above)) {
                    return None;
                }
                let name = variable(node, self.source)?;
                Gives::value(self.read_variable(name, self.source.span(node)))
            }
            _ => None,
        }
    }
}

/// The value that a child gave.
fn value_of<'g, 't>(gives: &'g Gives<'t>) -> Option<&'g Value<'t>> {
    match gives {
        Gives::Value(value) | Gives::Element(value, _) => Some(value),
        Gives::Type(_) | Gives::Arguments(_) => None,
    }
}

/// Whether a value is written out as `true` or as `false`; none for any other.
fn truth_of(value: &Value<'_>) -> Option<bool> {
    let is_it = |name: &str| value.term.kind == TermKind::Builtin(name.to_owned());
    if !value.is_written {
        None
    } else if is_it("true") {
        Some(true)
    } else {
        is_it("false").then_some(false)
    }
}
