//! Reads the facts out of a tree.
//!
//! The tree is gone through once, in the order of the text. A node is entered to say what holds for
//! what is in it, and left when the types of its children are known. Patterns are the exception: they
//! are read when the type of the value is known that they take apart.

mod generics;
mod items;
mod macros;
mod names;
mod patterns;
mod types;
mod values;

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;
use yw_code_model::facts::{LocalId, Reference, ReferenceRole, Target, Visibility};
use yw_code_model::gaps::GapReason;
use yw_code_model::reader::Budget;
use yw_code_model::terms::Term;

use super::fragments::Fragments;
use super::lookup::Lookup;
use super::standing::{Own, Standing};
use super::terms;
use super::written::Segment;
use crate::parts::gathering::Gathering;
use crate::parts::scopes::{Reach, Scopes};
use crate::parts::source::Source;
use crate::parts::walk::{Open, Visitor, Walked, Way, walk};
use generics::Generics;
use names::PathSoFar;
use types::Bounds;

/// Reads one file.
pub(super) struct Reader<'t, 'r> {
    source: &'r Source<'t>,
    lookup: Lookup<'t, 'r>,
    fragments: &'r Fragments<'t>,
    budget: &'r dyn Budget,
    facts: Gathering,
    /// The id of the node of each declaration.
    nodes: Vec<usize>,
    standing: Standing<'t>,
    scopes: Scopes,
    /// The declarations that the walk is in.
    held: Vec<Held>,
    /// The scopes of the outline that the walk is in.
    places: Vec<usize>,
    generics: Vec<Generics<'t>>,
    /// The type of each value that is being built with its fields.
    built: Vec<Term>,
    /// The value of each match whose arms are being read.
    matched: Vec<Term>,
    loops: Vec<Loop<'t>>,
    /// What is to be undone when the node of a depth is left.
    undo: Vec<(usize, Undo)>,
    depth: usize,
    /// The nodes whose parameters are those of the function that the walk is in.
    parameters: HashSet<usize>,
    /// The traits that a trait stands under are named in these nodes.
    supertraits: HashSet<usize>,
    /// The arguments of macros that are given by name.
    named_arguments: HashSet<usize>,
    /// The visibility written before a field without a name.
    visibility: Option<Visibility>,
    /// The types of the constants of this file, by item.
    constants: HashMap<usize, Term>,
    /// Whether only a type is asked for and nothing is stated.
    is_quiet: bool,
    /// What the whole tree of a quiet walk gave.
    answer: Option<Gives<'t>>,
}

/// What a node gives to the one above it.
pub(super) enum Gives<'t> {
    Nothing,
    /// The program does not go on behind it.
    Never,
    Term(Term),
    /// The first types of a list.
    Terms(Vec<Term>),
    /// A name whose use the node above decides.
    Path(PathSoFar<'t>),
    /// A method that is about to be called, with the types that are written behind its name.
    Method(Term, Segment<'t>, Vec<Term>),
    Bounds(Bounds),
}

/// A declaration that the walk is in.
#[derive(Debug, Clone, Copy)]
struct Held {
    id: LocalId,
    kind: HeldKind,
    /// The visibility of its members, where they have none of their own.
    members: Option<Visibility>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeldKind {
    Module,
    /// A trait or an implementation, whose functions are methods.
    Methods,
    Other,
}

/// A loop, for what is given by leaving it.
struct Loop<'t> {
    label: Option<&'t str>,
    gives: Option<Term>,
    is_left: bool,
}

#[derive(Debug, Clone, Copy)]
enum Undo {
    Held,
    Place,
    Scope,
    Generics,
    /// Ways meet. When only one was seen there is another that does nothing.
    Join {
        is_whole: bool,
    },
    /// A body ends that may run any number of times.
    Loop,
    Matched,
}

impl<'t, 'r> Reader<'t, 'r> {
    pub(super) fn new(
        source: &'r Source<'t>,
        lookup: Lookup<'t, 'r>,
        fragments: &'r Fragments<'t>,
        budget: &'r dyn Budget,
        is_test: bool,
    ) -> Self {
        Self {
            source,
            lookup,
            fragments,
            budget,
            facts: Gathering::new(),
            nodes: Vec::new(),
            standing: Standing::new(is_test),
            scopes: Scopes::new(),
            held: Vec::new(),
            places: vec![0],
            generics: Vec::new(),
            built: Vec::new(),
            matched: Vec::new(),
            loops: Vec::new(),
            undo: Vec::new(),
            depth: 0,
            parameters: HashSet::new(),
            supertraits: HashSet::new(),
            named_arguments: HashSet::new(),
            visibility: None,
            constants: HashMap::new(),
            is_quiet: false,
            answer: None,
        }
    }

    /// The facts of a tree, and the id of the node of each declaration. None when the budget ended
    /// first.
    pub(super) fn read(mut self, root: Node<'t>) -> Option<(Gathering, Vec<usize>)> {
        let budget = self.budget;
        match walk(root, &mut self, budget) {
            Walked::Stopped => None,
            Walked::Whole | Walked::Ended => Some((self.facts, self.nodes)),
        }
    }

    fn place(&self) -> usize {
        self.places.last().copied().unwrap_or_default()
    }

    /// Undoes something when the node is left that the walk has just reached.
    fn later(&mut self, undo: Undo) {
        self.undo.push((self.depth, undo));
    }

    fn open(&mut self, reach: Reach) {
        self.scopes.open(reach);
        self.later(Undo::Scope);
    }

    fn undo(&mut self) {
        while let Some((_, undo)) = self.undo.pop_if(|(depth, _)| *depth == self.depth) {
            match undo {
                Undo::Held => {
                    self.held.pop();
                }
                Undo::Place => {
                    self.places.pop();
                }
                Undo::Scope => self.scopes.close(),
                Undo::Generics => {
                    self.generics.pop();
                }
                Undo::Join { is_whole } => {
                    if !is_whole {
                        self.scopes.branch();
                    }
                    self.scopes.join();
                }
                Undo::Loop => self.scopes.leave_loop(),
                Undo::Matched => {
                    self.matched.pop();
                }
            }
        }
    }

    fn refer(&mut self, role: ReferenceRole, name: Segment<'t>, target: Target) {
        let Some(site) = self.source.site(self.source.span(name.node)) else {
            return;
        };
        self.refer_at(role, name.name, site, target);
    }

    fn refer_at(
        &mut self,
        role: ReferenceRole,
        name: &str,
        site: yw_code_model::place::Site,
        target: Target,
    ) {
        if self.is_quiet {
            return;
        }
        self.facts.refer(Reference {
            // The order of the text decides it in the end.
            id: LocalId(0),
            source: self.held.last().map(|held| held.id),
            name: name.to_owned(),
            role,
            target,
            conditions: self.standing.conditions().to_vec(),
            site,
        });
    }

    fn gap(&mut self, reason: GapReason, node: Node<'t>, detail: Option<&str>) {
        if let Some(site) = self.source.site(self.source.span(node))
            && !self.is_quiet
        {
            self.facts.gap(reason, site, detail);
        }
    }

    /// Passes a part of the text that could not be parsed.
    fn broken(&mut self, node: Node<'t>) {
        self.gap(GapReason::GrammarError, node, None);
        self.words(node);
    }

    fn enter_node(
        &mut self,
        node: Node<'t>,
        field: Option<&'t str>,
        above: Option<&Open<'t, Gives<'t>>>,
        own: Own<'t>,
    ) -> Way<'t> {
        self.enter_item(node, above, own)
            .or_else(|| self.enter_value(node, field, above))
            .unwrap_or(Way::Into)
    }

    fn leave_node(
        &mut self,
        left: Open<'t, Gives<'t>>,
        above: Option<&Open<'t, Gives<'t>>>,
    ) -> Gives<'t> {
        let kind = left.node.kind();
        if items::is_item(kind) {
            self.leave_item(&left);
            return Gives::Nothing;
        }
        let gives = if types::is_type(kind) {
            self.leave_type(left, above)
        } else {
            self.leave_value(left, above)
        };
        if let Gives::Term(term) = &gives
            && above.is_some_and(|above| above.node.kind() == items::NAMELESS_FIELDS)
        {
            self.state_result(term.clone());
        }
        gives
    }
}

impl<'t> Visitor<'t> for Reader<'t, '_> {
    type Gives = Gives<'t>;

    fn enter(
        &mut self,
        node: Node<'t>,
        field: Option<&'t str>,
        above: Option<&Open<'t, Gives<'t>>>,
    ) -> Way<'t> {
        if self.facts.is_full() {
            return Way::End;
        }
        let kind = node.kind();
        let around = above.map_or("", |above| above.node.kind());
        let is_attribute = matches!(kind, "attribute_item" | "inner_attribute_item");
        let is_in_broken = above.is_some_and(|above| above.node.is_error());
        if is_in_broken && !is_attribute && !node.is_extra() && !items::is_item(kind) {
            // An attribute before it speaks of something that could not be read.
            self.standing.begin();
            self.standing.end();
        }
        if node.is_error() || node.is_missing() {
            self.broken(node);
            if above.is_some() {
                return Way::Past;
            }
            // At the root the error is the file, which may hold items all the same.
            self.standing.begin();
            self.depth += 1;
            return Way::Into;
        }
        if !node.is_named() || node.is_extra() || is_passed(kind, field, around) {
            if kind == "visibility_modifier" && around == items::NAMELESS_FIELDS {
                self.visibility = Some(items::visibility(self.source.text(node)));
            }
            return Way::Past;
        }
        if is_attribute {
            self.standing.attribute(node, around, self.source);
            self.words(node);
            return Way::Past;
        }
        if is_in_broken && !items::is_item(kind) {
            return Way::Past;
        }
        let own = self.standing.begin();
        self.depth += 1;
        let way = self.enter_node(node, field, above, own);
        if matches!(way, Way::Past) {
            self.undo();
            self.depth -= 1;
            self.standing.end();
        }
        way
    }

    fn leave(
        &mut self,
        left: Open<'t, Gives<'t>>,
        above: Option<&Open<'t, Gives<'t>>>,
    ) -> Option<Gives<'t>> {
        let gives = self.leave_node(left, above);
        self.undo();
        self.depth -= 1;
        self.standing.end();
        if above.is_none() {
            self.answer = Some(gives);
            return None;
        }
        Some(gives)
    }
}

impl Gives<'_> {
    /// The type of a value, or of what a node of a type names.
    fn term(self) -> Option<Term> {
        match self {
            Self::Term(term) => Some(term),
            Self::Nothing
            | Self::Never
            | Self::Terms(_)
            | Self::Path(_)
            | Self::Method(..)
            | Self::Bounds(_) => None,
        }
    }
}

/// Takes what the child in a field gave, or a value that is not known.
fn taken<'t>(left: &mut Open<'t, Gives<'t>>, field: &str, source: &Source<'t>) -> Term {
    let at = source.span(left.node);
    left.parts
        .iter_mut()
        .find(|part| part.field == Some(field))
        .map(|part| std::mem::replace(&mut part.gives, Gives::Nothing))
        .and_then(Gives::term)
        .unwrap_or_else(|| terms::unknown(at))
}

/// The same for a node that has one child without a field.
fn only<'t>(left: &mut Open<'t, Gives<'t>>, source: &Source<'t>) -> Term {
    let at = source.span(left.node);
    left.parts
        .first_mut()
        .map(|part| std::mem::replace(&mut part.gives, Gives::Nothing))
        .and_then(Gives::term)
        .unwrap_or_else(|| terms::unknown(at))
}

/// Whether a node says nothing by itself: a mark, or a name that the node above it reads.
fn is_passed(kind: &str, field: Option<&str>, above: &str) -> bool {
    let is_mark = matches!(
        kind,
        "visibility_modifier"
            | "mutable_specifier"
            | "lifetime"
            | "lifetime_parameter"
            | "label"
            | "for_lifetimes"
            | "function_modifiers"
            | "extern_modifier"
            | "removed_trait_bound"
            | "use_bounds"
            | "shebang"
            | "string_content"
            | "escape_sequence"
            | "empty_statement"
    );
    // The arguments of a macro come here only when they were read as expressions.
    let is_of_macro =
        above == "macro_invocation" && (field == Some("macro") || kind == "token_tree");
    let is_read_above = match field {
        Some("name") => above != "struct_expression",
        Some("field") => true,
        Some("trait") => above == "function_type",
        Some("pattern") => above != "match_arm",
        _ => false,
    };
    is_mark || is_of_macro || is_read_above || above == "self_parameter"
}
