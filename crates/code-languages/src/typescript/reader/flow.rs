//! The ways on which the program goes through the statements, and the blocks that they stand in.

use std::mem::replace;
use std::ops::Range;

use tree_sitter::Node;
use yw_code_model::place::Span;
use yw_code_model::terms::{Term, TermKind};

use super::values::{Tag, Value};
use super::{Left, Reader, terms};
use crate::parts::checks::Checks;
use crate::parts::digests::Portion;
use crate::parts::scopes::Reach;
use crate::typescript::outline::{Change, Kind};
use crate::typescript::written::{Fixed, fixed, has_token, is_optional, named_children};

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
    /// What runs whichever way was left ends, and the program goes on as before it.
    Finally,
    /// The names of a block are no longer seen.
    Names,
    Function,
    /// A declaration ends.
    Held,
    Class,
    Receiver,
    Space,
    Switch,
}

/// A `switch` that the walk is in.
#[derive(Debug)]
pub(super) struct Switch<'t> {
    /// The member that it asks for, when it is one that may tell variants apart.
    tag: Option<Tag<'t>>,
    /// The block of its cases.
    body: Node<'t>,
    leads: Leads<'t>,
    before: Before,
    has_default: bool,
}

/// What leads to the present case of a `switch`.
#[derive(Debug)]
enum Leads<'t> {
    /// One of these values.
    Values(Vec<Fixed<'t>>),
    /// Any value that has no case.
    Default,
    /// Anything.
    Any,
}

/// How the case before the present one ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Before {
    /// The program does not go on from it, or there is none.
    Ended,
    /// It holds nothing and only adds its value.
    Empty,
    GoesOn,
}

impl<'t> Reader<'t, '_> {
    /// Notes what ends when a node is left.
    pub(super) fn later(&mut self, node: Node<'t>, opened: Opened) {
        self.opened.push((node.id(), opened));
    }

    fn has_opened(&self, node: Node<'t>, opened: Opened) -> bool {
        self.opened.last() == Some(&(node.id(), opened))
    }

    /// Whether every way through the present function comes to this place.
    pub(super) fn is_on_every_way(&self) -> bool {
        // What lies deeper is taken for a place that some ways leave out.
        let nearest = self.opened.iter().rev().take(DEEPEST_LOOPS);
        for (_, opened) in nearest {
            match opened {
                Opened::Function => return true,
                Opened::Fork | Opened::Maybe | Opened::Loop | Opened::Switch => return false,
                // What stands behind a `finally` runs whichever way was left.
                Opened::Finally
                | Opened::Names
                | Opened::Held
                | Opened::Class
                | Opened::Receiver
                | Opened::Space => {}
            }
        }
        false
    }

    /// Ends what a node has begun.
    pub(super) fn close(&mut self, node: Node<'t>) {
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
                Opened::Finally => {
                    // The way through it was only there to read it.
                    self.scopes.leave();
                    self.scopes.join();
                    if let Some(own) = node.child_by_field_name("finalizer") {
                        self.doubt(&own.byte_range());
                    }
                }
                Opened::Names => {
                    self.scopes.close();
                    self.forget_names(node);
                }
                Opened::Function => {
                    self.functions.pop();
                }
                Opened::Held => {
                    self.held.pop();
                }
                Opened::Class => self.leave_class(),
                Opened::Receiver => {
                    self.receivers.pop();
                }
                Opened::Space => {
                    self.spaces.pop();
                }
                Opened::Switch => {
                    self.switches.pop();
                }
            }
        }
    }

    pub(super) fn enter_block(&mut self, node: Node<'t>) {
        self.see_names(node, Reach::Block);
    }

    /// Notes the `;` behind what the head of a loop declares. It parts the head as the others do.
    pub(super) fn mark_head(&mut self, node: Node<'t>) {
        let first = node.child_by_field_name("initializer");
        if let Some(end) = first.and_then(|own| own.child(own.child_count().saturating_sub(1)))
            && end.kind() == ";"
        {
            self.mark(end, Portion::Tokens);
        }
    }

    pub(super) fn fork(&mut self, node: Node<'t>, opened: Opened, checks: Checks<'t>, holds: bool) {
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

    fn enter_loop(&mut self, node: Node<'t>, changed: &Range<usize>) {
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

    /// Takes into account that a part of the text may have run before the present place.
    fn doubt(&mut self, changed: &Range<usize>) {
        if self.scopes.is_deep() {
            return;
        }
        let Some(own) = self.functions.last() else {
            return;
        };
        for change in self.outline.changed_in(own.node, changed) {
            match change {
                Change::One(id) => {
                    let Some(own) = self.outline.binding(id) else {
                        continue;
                    };
                    if !matches!(own.kind, Kind::Variable) {
                        continue;
                    }
                    let whole = self.whole.get(&id).filter(|_| self.stated.contains(&id));
                    match whole.cloned() {
                        Some(whole) => self.scopes.assign(own.name, whole),
                        None => self.scopes.widen(own.name),
                    }
                }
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

    /// Says which way the program is on where a node begins.
    pub(super) fn reach(&mut self, node: Node<'t>, field: Option<&'t str>, above: &Left<'t>) {
        let around = above.node;
        match (around.kind(), field) {
            ("if_statement", Some("consequence")) => {
                let checks = self.condition(above);
                self.fork(around, Opened::Fork, checks, true);
            }
            ("if_statement", Some("alternative")) => {
                let checks = self.condition(above);
                self.branch(checks, false);
            }
            // What the body changes reaches the condition too.
            ("while_statement", Some("condition")) | ("do_statement", Some("body")) => {
                self.enter_loop(around, &around.byte_range());
            }
            ("while_statement", Some("body")) => {
                let checks = self.condition(above);
                self.apply(checks.when_true);
            }
            ("for_statement", Some("condition" | "increment" | "body")) => {
                if !self.has_opened(around, Opened::Loop) {
                    self.enter_loop(around, &(node.start_byte()..around.end_byte()));
                }
                if field == Some("increment") {
                    // It runs after the body, and not before the first time.
                    self.fork(node, Opened::Maybe, Checks::default(), true);
                } else if field == Some("body") {
                    let checks = self.condition(above);
                    self.apply(checks.when_true);
                }
            }
            ("for_in_statement", Some("body")) => self.go_through(node, above),
            ("switch_statement", Some("body")) => {
                self.switches.push(Switch {
                    tag: above.gave("value").and_then(|value| value.tag),
                    body: node,
                    leads: Leads::Any,
                    before: Before::Ended,
                    has_default: false,
                });
                self.later(around, Opened::Switch);
                self.enter_loop(around, &node.byte_range());
            }
            ("switch_body", _) => {
                self.fork(node, Opened::Maybe, Checks::default(), true);
                self.reach_case(node);
            }
            ("switch_case" | "switch_default", Some("body"))
                if around.child_by_field_name("body") == Some(node) =>
            {
                self.narrow_by_case();
            }
            // Whoever leaves it by its name goes on behind it.
            ("labeled_statement", Some("body")) => {
                self.enter_loop(around, &node.byte_range());
            }
            ("ternary_expression", Some("consequence")) => {
                let checks = self.condition(above);
                self.fork(around, Opened::Fork, checks, true);
            }
            ("ternary_expression", Some("alternative")) => {
                let checks = self.condition(above);
                self.branch(checks, false);
            }
            ("binary_expression", Some("right")) => self.reach_right(above),
            ("augmented_assignment_expression", Some("right")) => {
                if matches!(self.operator(around), "??=" | "||=" | "&&=") {
                    self.fork(node, Opened::Maybe, Checks::default(), true);
                }
            }
            // Behind a `?.` that gave nothing they are not run.
            ("call_expression", Some("arguments"))
                if is_optional(around)
                    || above.gave("function").is_some_and(|of| of.bare.is_some()) =>
            {
                self.fork(node, Opened::Maybe, Checks::default(), true);
            }
            ("try_statement", Some(field)) => self.reach_part_of_try(field, around),
            ("catch_clause", Some("body")) => {
                if let Some(name) = around.child_by_field_name("parameter") {
                    let at = self.source.span(name);
                    self.declare_value(name, &Value::unknown(at));
                }
            }
            _ => {}
        }
    }

    fn reach_right(&mut self, above: &Left<'t>) {
        let around = above.node;
        let left = above.gave("left");
        let checks = left.map(|left| self.checks(left)).unwrap_or_default();
        match self.operator(around) {
            "&&" => self.fork(around, Opened::Fork, checks, true),
            "||" => self.fork(around, Opened::Fork, checks, false),
            "??" => {
                let checks = left.map(|left| Checks::is_set(left.place, left.at));
                self.fork(around, Opened::Fork, checks.unwrap_or_default(), false);
            }
            _ => {}
        }
    }

    fn reach_part_of_try(&mut self, field: &str, around: Node<'t>) {
        match field {
            "body" => {
                if around.child_by_field_name("finalizer").is_some() {
                    self.fork(around, Opened::Finally, Checks::default(), true);
                }
                self.fork(around, Opened::Fork, Checks::default(), true);
            }
            "handler" => {
                self.scopes.branch();
                // Any part of what was tried may have run.
                if let Some(tried) = around.child_by_field_name("body") {
                    self.doubt(&tried.byte_range());
                }
            }
            "finalizer" => {
                if self.has_opened(around, Opened::Fork) {
                    self.opened.pop();
                    self.scopes.join();
                }
                // It runs whichever way was left, also when none goes on behind it.
                self.scopes.branch();
                let tried = around.child_by_field_name("body").unwrap_or(around);
                let last = around.child_by_field_name("handler").unwrap_or(tried);
                self.doubt(&(tried.start_byte()..last.end_byte()));
            }
            _ => {}
        }
    }

    /// What the condition of a statement says.
    fn condition(&self, above: &Left<'t>) -> Checks<'t> {
        let value = above.gave("condition");
        value.map(|value| self.checks(value)).unwrap_or_default()
    }

    /// Gives the values of a collection, or the names of what it holds, to the variables of a loop.
    fn go_through(&mut self, node: Node<'t>, above: &Left<'t>) {
        let around = above.node;
        self.enter_loop(around, &node.byte_range());
        let Some(target) = around.child_by_field_name("left") else {
            return;
        };
        let at = self.source.span(target);
        let operator = self.operator(around);
        let collection = above.gave("right");
        let element = match collection {
            Some(own) if operator == "of" => {
                let element = terms::element(&own.term, own.at);
                if has_token(around, "await") {
                    self.awaited(element, at)
                } else {
                    element
                }
            }
            _ if operator == "in" => terms::builtin("string", at),
            _ => terms::unknown(at),
        };
        let value = Value::of(element, at);
        if around.child_by_field_name("kind").is_some() {
            self.declare_value(target, &value);
        } else {
            self.assign_to(target, &value);
        }
    }

    /// Notes what leads to a case.
    fn reach_case(&mut self, node: Node<'t>) {
        let value = node.child_by_field_name("value");
        let value = value.and_then(|own| fixed(own, self.source));
        let Some(switch) = self.switches.last_mut() else {
            return;
        };
        match switch.before {
            Before::Ended => switch.leads = Leads::Values(Vec::new()),
            Before::Empty => {}
            Before::GoesOn => switch.leads = Leads::Any,
        }
        let is_default = node.kind() == "switch_default";
        match (&mut switch.leads, value) {
            (Leads::Values(values), Some(value)) => values.push(value),
            (Leads::Values(values), None) if is_default && values.is_empty() => {
                switch.leads = Leads::Default;
            }
            _ => switch.leads = Leads::Any,
        }
        switch.before = match node.child_by_field_name("body") {
            None => Before::Empty,
            Some(_) if named_children(node).pop().is_some_and(is_end) => Before::Ended,
            Some(_) => Before::GoesOn,
        };
    }

    /// Takes away the variants that a case is not reached with.
    fn narrow_by_case(&mut self) {
        let Some(switch) = self.switches.last_mut() else {
            return;
        };
        let Some(tag) = switch.tag else { return };
        let checks = match replace(&mut switch.leads, Leads::Any) {
            Leads::Values(values) => self.told_by_tag(tag, &values).when_true,
            Leads::Default if !switch.has_default => {
                switch.has_default = true;
                let body = switch.body;
                let values = self.values_in(body);
                self.told_by_tag(tag, &values).when_false
            }
            Leads::Default | Leads::Any => Vec::new(),
        };
        self.apply(checks);
    }

    /// The values that the cases of a `switch` are there for.
    fn values_in(&self, body: Node<'t>) -> Vec<Fixed<'t>> {
        let cases = named_children(body).into_iter();
        cases
            .filter_map(|case| fixed(case.child_by_field_name("value")?, self.source))
            .collect()
    }

    /// Leaves a node that is a statement which says where the program goes.
    pub(super) fn leave_statement(&mut self, left: &mut Left<'t>) -> bool {
        let node = left.node;
        match node.kind() {
            "if_statement" => {
                if node.child_by_field_name("alternative").is_none()
                    && self.has_opened(node, Opened::Fork)
                {
                    let checks = self.condition(left);
                    self.branch(checks, false);
                }
            }
            "return_statement" => {
                let at = self.source.span(node);
                let given = left.parts.pop().map(|part| part.gives.term);
                if let Some(own) = self.functions.last_mut() {
                    own.returns(given.unwrap_or_else(|| terms::null(at)));
                }
                self.scopes.leave();
            }
            "throw_statement" | "break_statement" | "continue_statement" => self.scopes.leave(),
            "yield_expression" => {
                if let Some(own) = self.functions.last_mut() {
                    own.is_generator = true;
                }
                return false;
            }
            _ => return false,
        }
        true
    }

    pub(super) fn operator(&self, node: Node<'t>) -> &'t str {
        let operator = node.child_by_field_name("operator");
        operator.map_or("", |operator| self.source.text(operator))
    }

    /// What waiting for a value gives.
    pub(super) fn awaited(&self, term: Term, at: Span) -> Term {
        if let Some(held) = terms::promised(&term) {
            return held.clone();
        }
        if let TermKind::Union(parts) = term.kind {
            let parts = parts.into_iter().map(|part| self.awaited(part, at));
            return terms::union(parts, at).unwrap_or_else(|| terms::unknown(at));
        }
        if self.may_be_promise(&term) {
            return terms::stated(TermKind::Awaited(Box::new(term)), at);
        }
        term
    }
}

/// Whether the program never goes on behind a statement.
fn is_end(node: Node<'_>) -> bool {
    let mut node = node;
    while node.kind() == "statement_block" {
        let Some(last) = named_children(node).pop() else {
            return false;
        };
        node = last;
    }
    matches!(
        node.kind(),
        "break_statement" | "return_statement" | "throw_statement" | "continue_statement"
    )
}
