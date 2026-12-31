//! Where ways part and meet, and what a variable is on each of them.

use std::collections::HashSet;
use std::ops::Range;

use tree_sitter::Node;

use super::super::outline::{Kind, parameter_name};
use super::super::terms;
use super::super::written::{only, parts};
use super::changes::drop_changed;
use super::values::Value;
use super::{DEEPEST_WALKS, Reader};
use crate::parts::checks::{Check, Checks};
use crate::parts::scopes::Reach;
use crate::parts::walk::Open;

/// How many loops inside each other have their variables widened.
const DEEPEST_LOOPS: usize = 64;

/// How many checks that were false are kept along a chain of `elif`.
const MOST_FALSES: usize = 32;

/// What is done when the walk leaves a node.
pub(super) enum Closer<'t> {
    Function {
        generics: usize,
        is_nested: bool,
        has_source: bool,
    },
    Class {
        generics: usize,
        has_source: bool,
    },
    /// The references belong to the declaration around again.
    Source,
    /// The ways meet.
    Join,
    /// The ways of the `except` clauses meet.
    Catches {
        /// What the clauses so far may have changed for those behind them.
        changed: HashSet<&'t str>,
    },
    /// Ways meet, of which the other one does nothing.
    BranchJoin,
    If {
        falses: Vec<Check<'t>>,
        /// What the conditions behind the first one change, which run on the ways that come yet.
        changed: HashSet<&'t str>,
        has_else: bool,
    },
    Loop,
    Match {
        takes_all: bool,
        /// What the patterns and the guards so far change, which run on the ways that come yet.
        changed: HashSet<&'t str>,
    },
    /// A lambda or a comprehension ends.
    Isolated,
}

impl<'t> Reader<'t, '_> {
    /// Ways part, of which the one that begins here knows what the checks say.
    fn part(&mut self, checks: &[Check<'t>]) {
        self.scopes.fork();
        self.scopes.branch();
        self.apply(checks);
    }

    /// The same for a node that may be passed by.
    fn guard(&mut self, node: Node<'t>, checks: &[Check<'t>]) {
        self.guard_behind(node, &HashSet::new(), checks);
    }

    /// The same for a node that stands before a condition which runs before it, with what that
    /// condition changes.
    fn guard_behind(&mut self, node: Node<'t>, changed: &HashSet<&'t str>, checks: &[Check<'t>]) {
        if !changed.is_empty() || !checks.is_empty() {
            self.scopes.fork();
            self.scopes.branch();
            self.widen_changed(changed);
            self.apply(checks);
            self.closers.push((node.id(), Closer::BranchJoin));
        }
    }

    /// The walk reaches a child of a node.
    pub(super) fn arrive(&mut self, node: Node<'t>, field: Option<&str>, above: &Open<'t, Value>) {
        let around = above.node;
        match (around.kind(), field) {
            ("if_statement", Some("consequence")) => {
                let checks = self.condition(around);
                self.part(&checks.when_true);
                let closer = Closer::If {
                    falses: checks.when_false,
                    changed: HashSet::new(),
                    has_else: false,
                };
                self.closers.push((around.id(), closer));
            }
            ("if_statement", Some("alternative")) => self.next_way(around, node),
            ("elif_clause", Some("consequence")) => {
                let checks = self.condition(around);
                self.apply(&checks.when_true);
                let condition = around.child_by_field_name("condition");
                let anew = condition.map(|condition| self.changed_in(condition.byte_range()));
                let anew = anew.unwrap_or_default();
                if let Some((
                    _,
                    Closer::If {
                        falses, changed, ..
                    },
                )) = self
                    .closers
                    .iter_mut()
                    .rev()
                    .find(|(_, closer)| matches!(closer, Closer::If { .. }))
                {
                    drop_changed(falses, &anew);
                    changed.extend(anew);
                    falses.extend(checks.when_false);
                    falses.truncate(MOST_FALSES);
                }
            }
            ("while_statement", Some("condition")) => self.enter_loop(around, around),
            ("while_statement", Some("body")) => {
                let checks = self.condition(around);
                self.guard(node, &checks.when_true);
            }
            // What a target is a part of is read when the names before it have their values, and in
            // a loop behind the rounds before.
            ("assignment", Some("left")) => {
                self.widen_for_target(node, self.statement..around.end_byte());
            }
            ("for_statement", Some("left")) | ("as_pattern", Some("alias")) => {
                self.widen_for_target(node, around.byte_range());
            }
            ("for_statement", Some("body")) => self.enter_for(node, above),
            ("class_definition", Some("body")) => {
                self.told.marks.members.insert(node.id());
            }
            ("try_statement", _) => self.arrive_in_try(around, node, field),
            ("match_statement", Some("body")) => {
                self.scopes.fork();
                let closer = Closer::Match {
                    takes_all: parts(node).into_iter().any(takes_all),
                    changed: HashSet::new(),
                };
                self.closers.push((node.id(), closer));
            }
            ("block", _) if node.kind() == "case_clause" => {
                let body = node.child_by_field_name("consequence");
                let end = body.map_or(node.end_byte(), |body| body.start_byte());
                self.next_clause(node.start_byte()..end);
            }
            ("boolean_operator", Some("right")) => {
                let checks = around
                    .child_by_field_name("left")
                    .map(|left| self.checks(left))
                    .unwrap_or_default();
                let is_or = around
                    .child_by_field_name("operator")
                    .is_some_and(|operator| operator.kind() == "or");
                let held = if is_or {
                    checks.when_false
                } else {
                    checks.when_true
                };
                self.guard(node, &held);
            }
            ("conditional_expression", _) if node.is_named() => {
                self.arrive_in_choice(around, node);
            }
            (
                "list_comprehension"
                | "set_comprehension"
                | "dictionary_comprehension"
                | "generator_expression",
                Some("body"),
            ) => {
                // Each round begins behind all that the rounds before it changed.
                let changed = self.changed_in(around.byte_range());
                let mut held = Vec::new();
                for clause in parts(around) {
                    if clause.kind() == "for_in_clause" {
                        // No check that stands before it is made again in its rounds.
                        drop_changed(&mut held, &changed);
                        let own = self.outline.changed_in(around.id(), clause.byte_range());
                        drop_changed(&mut held, &own);
                    } else if clause.kind() == "if_clause"
                        && let Some(condition) = only(clause)
                    {
                        drop_changed(&mut held, &self.changed_in(condition.byte_range()));
                        held.extend(self.checks(condition).when_true);
                    }
                }
                self.guard_behind(node, &changed, &held);
            }
            _ => {}
        }
    }

    fn condition(&mut self, node: Node<'t>) -> Checks<'t> {
        let condition = node.child_by_field_name("condition");
        condition
            .map(|condition| self.checks(condition))
            .unwrap_or_default()
    }

    /// The `elif` or the `else` of an `if`: what was false on the ways before holds on it.
    fn next_way(&mut self, statement: Node<'t>, clause: Node<'t>) {
        let before = self.closers.iter_mut().rev().find_map(|(node, closer)| {
            if *node != statement.id() {
                return None;
            }
            let Closer::If {
                falses,
                changed,
                has_else,
            } = closer
            else {
                return None;
            };
            *has_else |= clause.kind() == "else_clause";
            Some((falses.clone(), changed.clone()))
        });
        if let Some((falses, changed)) = before {
            self.scopes.branch();
            self.widen_changed(&changed);
            self.apply(&falses);
        }
    }

    /// A `case` or an `except` begins, on whose way the clauses before it were tried. This part of it
    /// may have run when the next one is.
    fn next_clause(&mut self, tried: Range<usize>) {
        self.scopes.branch();
        let anew = self.changed_in(tried);
        if let Some((_, Closer::Match { changed, .. } | Closer::Catches { changed })) =
            self.closers.last_mut()
        {
            let before = changed.clone();
            changed.extend(anew);
            self.widen_changed(&before);
        }
    }

    fn enter_loop(&mut self, closed_at: Node<'t>, body: Node<'t>) {
        self.scopes.enter_loop();
        self.loops += 1;
        if self.loops <= DEEPEST_LOOPS {
            self.widen(body.byte_range());
        }
        self.closers.push((closed_at.id(), Closer::Loop));
    }

    /// The body of a `for`, with what its names are given by each round.
    fn enter_for(&mut self, body: Node<'t>, statement: &Open<'t, Value>) {
        self.enter_loop(body, body);
        let at = self.source.span(body);
        let over = statement.gave("right").map(|value| value.term.clone());
        let held = over.map_or_else(|| terms::unknown(at), |over| terms::element(&over, at));
        if let Some(left) = statement.node.child_by_field_name("left") {
            self.bind_pattern(left, &Value::of(held), 0);
        }
    }

    /// The body of a `try` is one way. The `except` clauses begin where it may have broken off
    /// anywhere, so what it changes is doubted once for all of them, and they are ways inside that
    /// one.
    fn arrive_in_try(&mut self, statement: Node<'t>, node: Node<'t>, field: Option<&str>) {
        let body = statement.child_by_field_name("body");
        let range = body.map_or(0..0, |body| body.byte_range());
        match node.kind() {
            "block" if field == Some("body") => {
                let catches = parts(statement)
                    .into_iter()
                    .any(|part| part.kind() == "except_clause");
                if catches {
                    self.scopes.fork();
                    self.scopes.branch();
                    self.closers.push((statement.id(), Closer::Join));
                }
            }
            "except_clause" => {
                if self.waits(statement, false) {
                    self.go_on_with_else(statement);
                    self.scopes.branch();
                    self.widen(range);
                    self.scopes.fork();
                    let changed = HashSet::new();
                    self.closers
                        .push((statement.id(), Closer::Catches { changed }));
                }
                if self.waits(statement, true) {
                    self.next_clause(tried_before_next(node));
                }
            }
            "else_clause" => {
                self.end_catches(statement);
                if self.waits(statement, false) && !self.read_ahead.contains(&node.id()) {
                    self.scopes.branch();
                    self.widen(range);
                }
            }
            "finally_clause" => {
                self.end_catches(statement);
                if self.waits(statement, false) {
                    self.closers.pop();
                    self.scopes.join();
                }
                self.widen(statement.start_byte()..node.start_byte());
            }
            _ => {}
        }
    }

    /// Reads the `else` of a `try` on the way of the body, as it runs behind a body that did not break
    /// off. The names of a module and of a class are not followed along the ways, and each is
    /// declared where the text gives it first.
    fn go_on_with_else(&mut self, statement: Node<'t>) {
        let mut clauses = parts(statement).into_iter();
        let clause = clauses.find(|part| part.kind() == "else_clause");
        let is_followed = self.block_kind() == Kind::Function && self.walks < DEEPEST_WALKS;
        if let Some(clause) = clause.filter(|_| is_followed) {
            self.evaluate(clause);
            self.read_ahead.insert(clause.id());
        }
    }

    /// Whether the last thing that waits is the end of the ways of this `try`, or that of its
    /// `except` clauses.
    fn waits(&self, statement: Node<'t>, for_catches: bool) -> bool {
        self.closers.last().is_some_and(|(at, closer)| {
            *at == statement.id()
                && if for_catches {
                    matches!(closer, Closer::Catches { .. })
                } else {
                    matches!(closer, Closer::Join)
                }
        })
    }

    fn end_catches(&mut self, statement: Node<'t>) {
        if self.waits(statement, true) {
            self.closers.pop();
            self.scopes.join();
        }
    }

    /// One of the two sides of `a if condition else b`.
    fn arrive_in_choice(&mut self, choice: Node<'t>, node: Node<'t>) {
        let sides = parts(choice);
        let [first, condition, second] = sides.as_slice() else {
            return;
        };
        if node.id() == condition.id() {
            return;
        }
        let checks = self.checks(*condition);
        if node.id() == first.id() {
            let changed = self.changed_in(condition.byte_range());
            self.guard_behind(node, &changed, &checks.when_true);
        } else if node.id() == second.id() {
            self.guard(node, &checks.when_false);
        }
    }

    /// Does what waits for the walk to leave a node.
    pub(super) fn close(&mut self, node: Node<'t>) {
        while let Some((_, closer)) = self.closers.pop_if(|(at, _)| *at == node.id()) {
            match closer {
                Closer::Function {
                    generics,
                    is_nested,
                    has_source,
                } => self.leave_function(generics, is_nested, has_source),
                Closer::Class {
                    generics,
                    has_source,
                } => self.leave_class(generics, has_source),
                Closer::Source => {
                    self.sources.pop();
                }
                Closer::Join | Closer::Catches { .. } => self.scopes.join(),
                Closer::BranchJoin => {
                    self.scopes.branch();
                    self.scopes.join();
                }
                Closer::If {
                    falses,
                    changed,
                    has_else,
                } => {
                    if !has_else {
                        self.scopes.branch();
                        self.widen_changed(&changed);
                        self.apply(&falses);
                    }
                    self.scopes.join();
                }
                Closer::Loop => {
                    self.loops = self.loops.saturating_sub(1);
                    self.scopes.leave_loop();
                }
                Closer::Match { takes_all, changed } => {
                    if !takes_all {
                        self.scopes.branch();
                        self.widen_changed(&changed);
                    }
                    self.scopes.join();
                }
                Closer::Isolated => {
                    self.blocks.pop();
                    self.scopes.close();
                    self.scopes.branch();
                    self.scopes.join();
                }
            }
        }
    }

    /// The names of a lambda or of a comprehension are its own, and what is checked in it says
    /// nothing outside.
    fn isolate(&mut self, node: Node<'t>) {
        self.blocks.push(node.id());
        self.scopes.fork();
        self.scopes.branch();
        self.scopes.open(Reach::Closure);
        self.bind_names(node.id());
        self.closers.push((node.id(), Closer::Isolated));
    }

    pub(super) fn enter_lambda(&mut self, node: Node<'t>) {
        let parameters = node.child_by_field_name("parameters");
        let parameters = parameters.map(parts).unwrap_or_default();
        for parameter in &parameters {
            if let Some(value) = parameter.child_by_field_name("value") {
                self.evaluate(value);
            }
        }
        self.isolate(node);
        for parameter in parameters {
            if let Some(name) = parameter_name(parameter) {
                let at = self.source.span(name);
                self.bind_name(name, Some(terms::unknown(at)), None);
            }
        }
    }

    pub(super) fn enter_comprehension(&mut self, node: Node<'t>) {
        let clauses: Vec<Node<'t>> = parts(node)
            .into_iter()
            .filter(|part| part.kind() == "for_in_clause")
            .collect();
        // What the first clause goes over is read where the comprehension stands.
        let over = clauses
            .first()
            .and_then(|clause| clause.child_by_field_name("right"));
        let mut first = over.map(|over| self.evaluate(over));
        self.isolate(node);
        for clause in clauses {
            let at = self.source.span(clause);
            let value = first.take().or_else(|| {
                let over = clause.child_by_field_name("right");
                over.map(|over| self.evaluate(over))
            });
            let held = value.map_or_else(
                || terms::unknown(at),
                |value| terms::element(&value.term, at),
            );
            if let Some(left) = clause.child_by_field_name("left") {
                self.mark(Some(left));
                self.bind_pattern(left, &Value::of(held), 0);
            }
        }
    }
}

/// The part of an `except` that may have run when the next one is reached. Of `except*` each clause
/// may run behind the ones before it; the body of any other runs before no other clause.
fn tried_before_next(clause: Node<'_>) -> Range<usize> {
    let mut cursor = clause.walk();
    let mut children = clause.children(&mut cursor);
    let last = children.find(|child| matches!(child.kind(), "*" | "block"));
    match last.filter(|last| last.kind() == "block") {
        Some(body) => clause.start_byte()..body.start_byte(),
        None => clause.byte_range(),
    }
}

/// Whether a `case` takes every value, so that no other way is left.
fn takes_all(clause: Node<'_>) -> bool {
    if clause.kind() != "case_clause" || clause.child_by_field_name("guard").is_some() {
        return false;
    }
    parts(clause).into_iter().any(|pattern| {
        if pattern.kind() != "case_pattern" {
            return false;
        }
        match only(pattern) {
            None => true,
            Some(inner) => inner.kind() == "dotted_name" && parts(inner).len() == 1,
        }
    })
}
