//! Reads the facts out of a tree.
//!
//! The tree is gone through once, in the order of the text. A node is entered to say what holds for
//! what is in it, and left when the types of its children are known. What a value is given to is the
//! exception: it is read when the type of the value is known.

mod calls;
mod checks;
mod flow;
mod functions;
mod items;
mod names;
mod types;
mod values;
mod variables;

use std::collections::HashMap;

use tree_sitter::Node;
use yw_code_model::facts::{LocalId, NamePath, Reference, ReferenceRole, Target};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::reader::Budget;
use yw_code_model::terms::Term;

use super::comments::Comment;
use super::outline::Outline;
use super::terms;
use super::written::root;
use crate::parts::gathering::Gathering;
use crate::parts::limits::is_name;
use crate::parts::scopes::{Reach, Scopes};
use crate::parts::source::Source;
use crate::parts::walk::{Open, Visitor, Walked, Way, walk};
use flow::Opened;
use functions::Frame;
use items::{Class, Members, Nameless};
use values::Value;

/// Reads one file.
pub(super) struct Reader<'t, 'r> {
    source: &'r Source<'t>,
    outline: &'r Outline<'t>,
    budget: &'r dyn Budget,
    facts: Gathering,
    /// The id of the node of each declaration; none for one that stands in a comment.
    nodes: Vec<Option<usize>>,
    /// Whether the file declares something for others.
    declares: bool,
    is_test: bool,
    scopes: Scopes,
    /// The part of the file by namespace.
    space: usize,
    /// The declarations that the walk is in.
    held: Vec<LocalId>,
    classes: Vec<Class<'t>>,
    /// The classes without a name that the walk is in, from the word `class` on.
    unnamed: Vec<Nameless>,
    /// The functions that the walk is in; the first is the file itself.
    functions: Vec<Frame<'t, 'r>>,
    /// The parameters of the types around this place, by name, with the types they stand under.
    generics: Vec<HashMap<&'t str, Vec<NamePath>>>,
    /// What ends with the node that it belongs to.
    opened: Vec<(usize, Opened)>,
    /// The comment right before the next node.
    comment: Option<Node<'t>>,
    /// The calls that the walk is in of which each declares a constant.
    defined: Vec<(usize, LocalId)>,
    /// What a comment says of the variables of the present statement.
    said: Vec<(&'t str, Term)>,
    /// The collections that are gone through, each with what its values are given to.
    targets: Vec<(usize, Node<'t>)>,
    /// For each `match` that the walk is in, whether its arms are taken by being true or by being
    /// false; none where it compares with anything else.
    matched: Vec<Option<bool>>,
    /// What the present list of properties or constants has in common.
    members: Members,
    /// Where each variable was last given a value.
    given: HashMap<&'t str, usize>,
    /// How many classes without a name each place holds.
    nameless: HashMap<String, u32>,
}

/// What a node gives to the one above it.
pub(super) enum Gives<'t> {
    Value(Box<Value<'t>>),
    /// A type that is named.
    Type(Term),
    Arguments(Vec<(Node<'t>, Value<'t>)>),
    /// A value of an array, and whether it has a key.
    Element(Box<Value<'t>>, bool),
}

impl<'t> Gives<'t> {
    fn value(value: Value<'t>) -> Option<Self> {
        Some(Self::Value(Box::new(value)))
    }

    fn into_value(self) -> Option<Value<'t>> {
        match self {
            Self::Value(value) | Self::Element(value, _) => Some(*value),
            Self::Type(_) | Self::Arguments(_) => None,
        }
    }

    fn into_type(self) -> Option<Term> {
        match self {
            Self::Type(term) => Some(term),
            Self::Value(_) | Self::Arguments(_) | Self::Element(..) => None,
        }
    }
}

impl<'t, 'r> Reader<'t, 'r> {
    pub(super) fn new(
        source: &'r Source<'t>,
        outline: &'r Outline<'t>,
        budget: &'r dyn Budget,
        declares: bool,
        is_test: bool,
    ) -> Self {
        Self {
            source,
            outline,
            budget,
            facts: Gathering::new(),
            nodes: Vec::new(),
            declares,
            is_test,
            scopes: Scopes::new(),
            space: 0,
            held: Vec::new(),
            classes: Vec::new(),
            unnamed: Vec::new(),
            functions: Vec::new(),
            generics: Vec::new(),
            opened: Vec::new(),
            comment: None,
            defined: Vec::new(),
            said: Vec::new(),
            targets: Vec::new(),
            matched: Vec::new(),
            members: Members::default(),
            given: HashMap::new(),
            nameless: HashMap::new(),
        }
    }

    /// The facts of a tree, and the id of the node of each declaration. None when the budget ended
    /// first.
    pub(super) fn read(mut self, root: Node<'t>) -> Option<(Gathering, Vec<Option<usize>>)> {
        self.scopes.open(Reach::Function);
        self.functions.push(Frame::of_file(self.outline.body(root)));
        let budget = self.budget;
        match walk(root, &mut self, budget) {
            Walked::Stopped => None,
            Walked::Whole | Walked::Ended => Some((self.facts, self.nodes)),
        }
    }

    /// States where a name leads that stands here.
    fn refer(&mut self, role: ReferenceRole, name: &str, target: Target, at: Span) {
        let Some(site) = self.source.site(at).filter(|_| is_name(name)) else {
            return;
        };
        self.facts.refer(Reference {
            id: LocalId(0),
            source: self.held.last().copied(),
            name: name.to_owned(),
            role,
            target,
            conditions: Vec::new(),
            site,
        });
    }

    fn gap(&mut self, reason: GapReason, at: Span, detail: Option<&str>) {
        if let Some(site) = self.source.site(at) {
            self.facts.gap(reason, site, detail);
        }
    }

    /// Takes a part of the text that could not be parsed. Its names are kept, so that a search for
    /// one of them does not claim that it is not there.
    fn pass_broken(&mut self, node: Node<'t>) {
        self.gap(GapReason::GrammarError, self.source.span(node), None);
        let text = self.source.text(node);
        for word in text.split(|letter: char| {
            letter.is_ascii() && !letter.is_ascii_alphanumeric() && letter != '_'
        }) {
            if !word.starts_with(|letter: char| letter.is_ascii_digit()) {
                self.facts.word(word);
            }
        }
    }

    /// The comment that stands right before a node.
    fn comment_before(&mut self) -> Comment<'t> {
        let node = self.comment.take();
        node.map(|node| Comment::of(node, self.source))
            .unwrap_or_default()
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
        if node.is_error() || node.is_missing() {
            if above.is_some() || node.child_count() == 0 {
                self.pass_broken(node);
                return Way::Past;
            }
            // The whole text is broken, and what can be told of it is still told.
            self.gap(GapReason::GrammarError, self.source.span(node), None);
        }
        if node.kind() == "comment" {
            if self.source.text(node).starts_with("/**") {
                self.comment = Some(node);
            }
            return Way::Past;
        }
        let comment = self.comment_before();
        if !node.is_named() {
            self.hear_variables(&comment, None);
            return Way::Past;
        }
        if let Some(above) = above {
            self.reach(node, field, above);
        }
        self.begin(node, field, above, &comment)
    }

    fn leave(
        &mut self,
        mut left: Open<'t, Gives<'t>>,
        above: Option<&Open<'t, Gives<'t>>>,
    ) -> Option<Gives<'t>> {
        let gives = self.finish(&mut left, above);
        self.close(left.node, above);
        gives
    }
}

impl<'t> Reader<'t, '_> {
    /// Says what holds in a node that the walk is about to go into.
    fn begin(
        &mut self,
        node: Node<'t>,
        field: Option<&'t str>,
        above: Option<&Open<'t, Gives<'t>>>,
        comment: &Comment<'t>,
    ) -> Way<'t> {
        let around = above.map_or("", |above| above.node.kind());
        match node.kind() {
            "class_declaration"
            | "interface_declaration"
            | "trait_declaration"
            | "enum_declaration" => self.enter_class(node, comment),
            "anonymous_class" => self.enter_nameless_class(node),
            "attribute_list" if around == "anonymous_class" => {
                self.enter_part_of_nameless_class(node, None);
            }
            "declaration_list" if around == "anonymous_class" => {
                self.enter_part_of_nameless_class(node, above.map(|above| above.node));
            }
            "function_definition" => self.enter_function(node, comment),
            "method_declaration" => self.enter_method(node, comment),
            "anonymous_function" => self.enter_closure(node),
            "arrow_function" => self.enter_arrow(node),
            "property_hook" => self.enter_hook(node),
            "property_hook_list" => self.hold_hooks(node),
            "property_declaration" | "const_declaration" => {
                self.enter_members(node, around, comment);
            }
            "property_element" => self.enter_property(node, above),
            "const_element" => self.enter_constant(node, above),
            "enum_case" => self.enter_case(node),
            "property_promotion_parameter" | "simple_parameter" | "variadic_parameter" => {
                self.enter_parameter(comment);
            }
            "use_declaration" => {
                self.mix_in(node);
                return Way::Past;
            }
            // The class that they are of has read them.
            "base_clause" | "class_interface_clause" => return Way::Past,
            "namespace_definition" => {
                self.space = self.outline.space_of(node);
                self.hear_variables(comment, None);
            }
            "namespace_name" => return Way::Past,
            "namespace_use_declaration" => {
                self.hear_variables(comment, None);
                self.take_in(node);
                return Way::Past;
            }
            "named_label_statement" => {
                // Whoever jumps here brings the variables as they are there.
                self.lose_all();
                return Way::Past;
            }
            "dynamic_variable_name" if matches!(around, "encapsed_string" | "heredoc_body") => {
                if let Some(name) = unsigned(node) {
                    self.read_variable(self.source.text(name), self.source.span(name));
                    return Way::Past;
                }
            }
            "function_call_expression" => self.define(node),
            // What stands in a name was read with it.
            "name" | "qualified_name" | "relative_name"
                if matches!(
                    around,
                    "variable_name" | "qualified_name" | "relative_name" | "namespace_name"
                ) =>
            {
                return Way::Past;
            }
            "variable_name"
                if around == "scoped_property_access_expression" && field == Some("name") =>
            {
                return Way::Past;
            }
            kind if is_statement(kind) => self.hear_variables(comment, Some(node)),
            _ => self.hear_variables(comment, None),
        }
        Way::Into
    }

    /// States what a node is that the walk has gone through, and says what it gives.
    fn finish(
        &mut self,
        left: &mut Open<'t, Gives<'t>>,
        above: Option<&Open<'t, Gives<'t>>>,
    ) -> Option<Gives<'t>> {
        let kind = left.node.kind();
        match kind {
            "name" | "qualified_name" | "relative_name" => self.name(left, above?),
            "relative_scope" => Some(Gives::Type(self.relative_scope(left.node))),
            "named_type"
            | "primitive_type"
            | "bottom_type"
            | "optional_type"
            | "union_type"
            | "intersection_type"
            | "disjunctive_normal_form_type"
            | "type_list" => self.type_of(left).map(Gives::Type),
            "function_definition" | "method_declaration" => {
                self.leave_function(left);
                None
            }
            "anonymous_function" | "arrow_function" => Gives::value(self.leave_closure(left)),
            "property_promotion_parameter" | "simple_parameter" | "variadic_parameter" => {
                self.leave_parameter(left);
                None
            }
            "property_element" => {
                self.leave_property(left);
                None
            }
            "const_element" => {
                self.leave_constant(left);
                None
            }
            "anonymous_class" => self.leave_nameless_class(left.node).map(Gives::Type),
            "namespace_definition" => {
                if left.node.child_by_field_name("body").is_some() {
                    self.space = 0;
                }
                None
            }
            _ => self
                .leave_statement(left, above)
                .or_else(|| self.value(left, above)),
        }
    }
}

/// The variable that a text takes in without its sign, as `${name}` or `${name[1]}`.
fn unsigned(node: Node<'_>) -> Option<Node<'_>> {
    let name = root(node.named_child(0)?);
    (name.kind() == "name").then_some(name)
}

/// Whether a comment before a node may state the variables that it gives a value to.
fn is_statement(kind: &str) -> bool {
    matches!(
        kind,
        "expression_statement" | "foreach_statement" | "while_statement" | "if_statement"
    )
}

/// Takes what the child in a field gave.
fn taken<'t>(left: &mut Open<'t, Gives<'t>>, field: &str) -> Option<Gives<'t>> {
    let at = left
        .parts
        .iter()
        .position(|part| part.field == Some(field))?;
    Some(left.parts.remove(at).gives)
}

/// The value that the child in a field gave; one of which nothing is known when it gave none.
fn taken_value<'t>(left: &mut Open<'t, Gives<'t>>, field: &str, source: &Source<'t>) -> Value<'t> {
    let node = left.node.child_by_field_name(field).unwrap_or(left.node);
    taken(left, field)
        .and_then(Gives::into_value)
        .unwrap_or_else(|| Value::unknown(source.span(node)))
}

/// The value of the only child, or of the first.
fn first_value<'t>(left: &mut Open<'t, Gives<'t>>, source: &Source<'t>) -> Value<'t> {
    let first = (!left.parts.is_empty()).then(|| left.parts.remove(0).gives);
    first
        .and_then(Gives::into_value)
        .unwrap_or_else(|| Value::unknown(source.span(left.node)))
}
