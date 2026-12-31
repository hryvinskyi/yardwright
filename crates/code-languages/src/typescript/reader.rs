//! Reads the facts out of a tree.
//!
//! The tree is gone through once, in the order of the text. A node is entered to say what holds for
//! what is in it, and left when the values of its children are known. A type that the text states is
//! read where it is needed; the names in it are stated when the walk comes to them.

mod calls;
mod checks;
mod elements;
mod flow;
mod functions;
mod items;
mod members;
mod modules;
mod names;
mod rebound;
mod types;
mod values;
mod variables;
mod variants;

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use tree_sitter::Node;
use yw_code_model::facts::{LocalId, NamePath, Reference, ReferenceRole, Target};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Directory;
use yw_code_model::place::Span;
use yw_code_model::reader::Budget;
use yw_code_model::terms::Term;

use super::comments::Comment;
use super::outline::{BindingId, Outline};
use super::portions::Marked;
use super::terms;
use super::written::{first_child, is_no_expression, literal, named_children};
use crate::parts::digests::Portion;
use crate::parts::gathering::Gathering;
use crate::parts::limits::is_name;
use crate::parts::scopes::Scopes;
use crate::parts::source::Source;
use crate::parts::walk::{Open, Visitor, Walked, Way, walk};
use flow::{Opened, Switch};
use functions::{Frame, Receiver};
use items::Key;
use members::Class;
use rebound::Rebound;
use values::Value;
use variants::Shapes;

/// What is known of a file before its text is read.
#[derive(Debug, Clone, Copy)]
pub(super) struct File<'f> {
    pub(super) module: &'f [String],
    pub(super) directory: &'f Directory,
    /// Whether comments state types.
    pub(super) hears: bool,
    pub(super) is_test: bool,
}

/// What a value is given to that makes a declaration of it.
#[derive(Debug, Default)]
struct Given<'t> {
    id: Option<LocalId>,
    comment: Comment<'t>,
    /// Whether a type says already what calling it gives.
    has_result: bool,
    /// What `this` is in a function that is given to a member.
    receiver: Receiver,
}

/// The members of an enum, however often it is written. Inside it each is seen by its name alone.
#[derive(Debug)]
struct Variants<'t> {
    names: HashSet<&'t str>,
    /// How many functions are around the enum.
    depth: usize,
}

/// Reads one file.
pub(super) struct Reader<'t, 'r> {
    source: &'r Source<'t>,
    outline: &'r Outline<'t>,
    budget: &'r dyn Budget,
    file: File<'r>,
    /// Whether a part of the text could not be parsed.
    is_broken: bool,
    facts: Gathering,
    /// The nodes that each declaration is written in.
    nodes: Vec<Vec<usize>>,
    marked: Marked,
    /// The declarations by what makes them one, however often they are written.
    keys: HashMap<Key, LocalId>,
    scopes: Scopes,
    /// The bindings of each name that is seen from here, the innermost last: of values and of types.
    values: HashMap<&'t str, Vec<BindingId>>,
    types: HashMap<&'t str, Vec<BindingId>>,
    /// The namespaces that the walk is in; the first is the file.
    spaces: Vec<usize>,
    /// The declarations that the walk is in.
    held: Vec<LocalId>,
    classes: Vec<Class<'t>>,
    receivers: Vec<Receiver>,
    /// The functions that the walk is in; the first is the file itself.
    functions: Vec<Frame<'t>>,
    /// What ends with the node that it belongs to.
    opened: Vec<(usize, Opened)>,
    switches: Vec<Switch<'t>>,
    /// The comment before the next declaration or value.
    comment: Option<Node<'t>>,
    /// What a name is used for, where the node above it does not tell.
    roles: HashMap<usize, ReferenceRole>,
    /// Nodes that were read with another one.
    passed: HashSet<usize>,
    given: HashMap<usize, Given<'t>>,
    /// The declarations that have the type of a value, by the node that the value stands in.
    results: HashMap<usize, LocalId>,
    /// What the file gives another value.
    rebound: Rebound,
    /// The values that names which are passed on have so far.
    offered: HashSet<(&'t str, NamePath)>,
    /// The objects whose members the file passes on.
    passes_on: HashSet<usize>,
    /// The types of variables as no check has changed them.
    whole: HashMap<BindingId, Term>,
    /// The variables whose type is stated, so that nothing which they are given changes it.
    stated: HashSet<BindingId>,
    /// The declarations of variables that are there for the whole file.
    constants: HashMap<BindingId, LocalId>,
    /// Where the names lead that `import a = B.c` gives to what a namespace holds.
    renamed: HashMap<BindingId, NamePath>,
    /// What calling a variable gives.
    called: HashMap<BindingId, Term>,
    /// Where each variable was last given a value.
    changed: HashMap<&'t str, usize>,
    /// The rest of the target behind each variable in it, where the variable has its new value.
    renewed: HashMap<&'t str, Range<usize>>,
    /// The values that parts of patterns have when nothing is given for them.
    defaults: HashMap<usize, Term>,
    /// The types that comments give to values.
    casts: HashMap<usize, Term>,
    /// The types that comments state of members, by the node that names each where it is given a
    /// value.
    said: HashMap<usize, Term>,
    /// The declarations whose signatures are written apart from their code.
    by_signature: HashSet<LocalId>,
    /// How many classes without a name each place holds.
    nameless: HashMap<String, u32>,
    shapes: Shapes<'t>,
    variants: HashMap<LocalId, Variants<'t>>,
}

type Left<'t> = Open<'t, Box<Value<'t>>>;

/// The facts of a file, the nodes of each declaration, and what nodes are for the digests.
type Read = (Gathering, Vec<Vec<usize>>, Marked);

impl<'t, 'r> Reader<'t, 'r> {
    pub(super) fn new(
        source: &'r Source<'t>,
        outline: &'r Outline<'t>,
        budget: &'r dyn Budget,
        file: File<'r>,
    ) -> Self {
        Self {
            source,
            outline,
            budget,
            file,
            is_broken: false,
            facts: Gathering::new(),
            nodes: Vec::new(),
            marked: Marked::new(),
            keys: HashMap::new(),
            scopes: Scopes::new(),
            values: HashMap::new(),
            types: HashMap::new(),
            spaces: vec![0],
            held: Vec::new(),
            classes: Vec::new(),
            receivers: vec![Receiver::Nobody],
            functions: Vec::new(),
            opened: Vec::new(),
            switches: Vec::new(),
            comment: None,
            roles: HashMap::new(),
            passed: HashSet::new(),
            given: HashMap::new(),
            results: HashMap::new(),
            rebound: Rebound::default(),
            offered: HashSet::new(),
            passes_on: HashSet::new(),
            whole: HashMap::new(),
            stated: HashSet::new(),
            constants: HashMap::new(),
            renamed: HashMap::new(),
            called: HashMap::new(),
            changed: HashMap::new(),
            renewed: HashMap::new(),
            defaults: HashMap::new(),
            casts: HashMap::new(),
            said: HashMap::new(),
            by_signature: HashSet::new(),
            nameless: HashMap::new(),
            shapes: Shapes::default(),
            variants: HashMap::new(),
        }
    }

    /// None when the budget ended first.
    pub(super) fn read(mut self, root: Node<'t>) -> Option<Read> {
        self.functions.push(Frame::of_file(root));
        self.is_broken = root.has_error();
        let budget = self.budget;
        match walk(root, &mut self, budget) {
            Walked::Stopped => None,
            Walked::Whole | Walked::Ended => {
                self.tell_rebound();
                Some((self.facts, self.nodes, self.marked))
            }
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

    fn gap(&mut self, reason: GapReason, at: Span) {
        if let Some(site) = self.source.site(at) {
            self.facts.gap(reason, site, None);
        }
    }

    /// Takes a part of the text that could not be parsed. Its names are kept, so that a search for
    /// one of them does not claim that it is not there.
    fn pass_broken(&mut self, node: Node<'t>) {
        self.gap(GapReason::GrammarError, self.source.span(node));
        self.keep_words(node);
    }

    /// Keeps the names in a part of the text that states nothing.
    fn keep_words(&mut self, node: Node<'t>) {
        let text = self.source.text(node);
        for word in text.split(parts_names) {
            if !word.starts_with(|letter: char| letter.is_ascii_digit()) {
                self.facts.word(word);
            }
        }
    }

    /// Keeps a name in quotes where a part of the text could not be parsed. It may name a member of
    /// what stands in that part, as in `import('./x').A['name']`, which the tree does not tell.
    fn keep_quoted(&mut self, node: Node<'t>) {
        let own = literal(node, self.source).filter(|_| self.is_broken);
        if own.is_some_and(|own| !own.text.contains(parts_names)) {
            self.keep_words(node);
        }
    }

    /// Says what a node is for the digests.
    fn mark(&mut self, node: Node<'t>, portion: Portion) {
        self.marked.insert(node.id(), portion);
    }

    /// Takes the comment that stands before a declaration or a value.
    fn take_comment(&mut self) -> Comment<'t> {
        let node = self.comment.take();
        node.map(|node| Comment::of(node, self.source))
            .unwrap_or_default()
    }
}

impl<'t> Visitor<'t> for Reader<'t, '_> {
    type Gives = Box<Value<'t>>;

    fn enter(
        &mut self,
        node: Node<'t>,
        field: Option<&'t str>,
        above: Option<&Left<'t>>,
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
            self.gap(GapReason::GrammarError, self.source.span(node));
        }
        if node.kind() == "comment" {
            if self.file.hears && self.source.text(node).starts_with("/**") {
                self.comment = Some(node);
                self.declare_said(node);
            }
            return Way::Past;
        }
        if !node.is_named() || self.passed.remove(&node.id()) {
            return Way::Past;
        }
        self.keep_quoted(node);
        let comment = if goes_before(node.kind()) {
            Comment::default()
        } else {
            self.take_comment()
        };
        if let Some(above) = above {
            self.reach(node, field, above);
        }
        self.begin(node, field, above, comment)
    }

    fn leave(&mut self, mut left: Left<'t>, above: Option<&Left<'t>>) -> Option<Box<Value<'t>>> {
        let value = self.finish(&mut left, above);
        self.close(left.node);
        value.map(Box::new)
    }
}

/// Whether a letter stands between names and in none of them.
const fn parts_names(letter: char) -> bool {
    letter.is_ascii() && !letter.is_ascii_alphanumeric() && !matches!(letter, '_' | '$')
}

/// Whether what a comment before a node says is said of something inside it.
fn goes_before(kind: &str) -> bool {
    matches!(
        kind,
        "export_statement"
            | "lexical_declaration"
            | "variable_declaration"
            | "expression_statement"
            | "assignment_expression"
            | "decorator"
    )
}

/// Whether a node is all of a type like `import('./x').A`, and neither a part of one nor a value that
/// `typeof` or a decorator takes.
fn is_type(node: Node<'_>, around: Option<Node<'_>>) -> bool {
    let is_part = around.is_some_and(|around| {
        matches!(
            around.kind(),
            "type_query"
                | "decorator"
                | "member_expression"
                | "subscript_expression"
                | "call_expression"
                | "instantiation_expression"
        )
    });
    is_no_expression(node) && !is_part
}

impl<'t> Reader<'t, '_> {
    /// Says what holds in a node that the walk is about to go into.
    fn begin(
        &mut self,
        node: Node<'t>,
        field: Option<&'t str>,
        above: Option<&Left<'t>>,
        comment: Comment<'t>,
    ) -> Way<'t> {
        let around = above.map(|above| above.node);
        match node.kind() {
            "import_statement" => {
                self.take_in(node);
                return Way::Past;
            }
            "export_statement" => return self.enter_export(node),
            "import_alias"
            | "namespace_export"
            | "statement_identifier"
            | "jsx_namespace_name"
            | "nested_identifier" => {
                self.keep_words(node);
                return Way::Past;
            }
            // One that holds only a comment gives nothing.
            "jsx_expression" if named_children(node).is_empty() => {
                self.mark(node, Portion::Nothing);
            }
            // The element that it ends says what its name stands for.
            "jsx_closing_element" => return Way::Past,
            "variable_declarator" => return self.enter_variable(node, around, comment),
            "function_declaration" | "generator_function_declaration" | "function_signature" => {
                self.enter_function(node, &comment);
            }
            "function_expression" | "generator_function" | "arrow_function" => {
                self.enter_function_value(node, comment);
            }
            "method_definition" | "method_signature" | "abstract_method_signature" => {
                self.enter_method(node, around, &comment);
            }
            "class_declaration" | "abstract_class_declaration" | "class" => self.enter_class(node),
            "interface_declaration" => self.enter_interface(node),
            "type_alias_declaration" => self.enter_alias(node),
            "enum_declaration" => self.enter_enum(node),
            "internal_module" | "module" => self.enter_namespace(node),
            "property_identifier" | "string" | "enum_assignment"
                if around.is_some_and(|around| around.kind() == "enum_body") =>
            {
                self.enter_variant(node);
            }
            "public_field_definition" | "field_definition" | "property_signature" => {
                self.enter_field(node, around, comment);
            }
            "class_static_block" => {
                self.receive(node, Receiver::Class);
                self.mark(node, Portion::Body);
            }
            "object" => self.enter_object(node),
            "shorthand_property_identifier" => return self.meet_shorthand(node, around),
            "pair" => self.enter_pair(node, around, comment),
            "spread_element" => self.enter_spread(node, around),
            "assignment_expression" => {
                self.renew(node);
                return self.enter_assignment(node);
            }
            "augmented_assignment_expression" => self.enter_change(node),
            "call_expression" => {
                self.mark_called(node);
                self.enter_gifts(node);
            }
            "new_expression" => self.mark_called(node),
            "binary_expression" => self.mark_class_of_check(node),
            "parenthesized_expression" => self.hear_cast(node, &comment),
            "extends_clause" | "class_heritage" | "implements_clause" | "extends_type_clause" => {
                self.mark_supertypes(node);
            }
            "nested_type_identifier" => {
                self.refer_to_nested_type(node);
                return Way::Past;
            }
            "decorator" => self.meet_decorator(node, around),
            "jsx_opening_element" | "jsx_self_closing_element" => {
                self.call_component(node);
            }
            "identifier" | "member_expression"
                if field == Some("name")
                    && around.is_some_and(|around| around.kind().starts_with("jsx_")) =>
            {
                return Way::Past;
            }
            "type_predicate" => {
                self.passed
                    .extend(node.child_by_field_name("name").map(|own| own.id()));
            }
            "asserts" => {
                let own = first_child(node);
                let own = own.filter(|own| own.kind() == "identifier");
                self.passed.extend(own.map(|own| own.id()));
            }
            "statement_block" if self.outline.space_of(node).is_some() => {
                // Its names are read as they are meant in it.
                self.spaces.extend(self.outline.space_of(node));
                self.enter_block(node);
                self.later(node, Opened::Space);
            }
            "for_statement" => {
                self.mark_head(node);
                self.enter_block(node);
            }
            "for_in_statement" => {
                self.renew(node);
                self.enter_block(node);
            }
            "program"
            | "statement_block"
            | "catch_clause"
            | "switch_body"
            | "function_type"
            | "constructor_type"
            | "call_signature"
            | "construct_signature" => self.enter_block(node),
            _ if around.is_none() => self.enter_block(node),
            _ => {}
        }
        Way::Into
    }

    /// States what a node is that the walk has gone through, and says what it gives.
    fn finish(&mut self, left: &mut Left<'t>, above: Option<&Left<'t>>) -> Option<Value<'t>> {
        let around = above.map(|above| above.node);
        if around.is_some_and(|around| self.is_parameter_list(around))
            || (left.field == Some("parameter")
                && around.is_some_and(|around| around.kind() == "arrow_function"))
        {
            self.leave_parameter(left);
            return None;
        }
        match left.node.kind() {
            "function_declaration"
            | "generator_function_declaration"
            | "function_signature"
            | "method_definition"
            | "method_signature"
            | "abstract_method_signature" => {
                self.leave_function(left);
                None
            }
            "function_expression" | "generator_function" | "arrow_function" => {
                Some(self.leave_function(left))
            }
            "variable_declarator" => {
                self.leave_variable(left);
                None
            }
            "public_field_definition" | "field_definition" => {
                self.leave_field(left);
                None
            }
            "pair" => {
                self.leave_pair(left);
                None
            }
            "class" => Some(self.class_value(left.node)),
            "decorator" => {
                if around.is_some_and(|around| {
                    matches!(around.kind(), "class_body" | "export_statement")
                }) {
                    self.rebound.decorate_next();
                }
                None
            }
            "export_statement" => {
                self.leave_export(left);
                None
            }
            "type_identifier" => {
                self.refer_to_type(left, around);
                None
            }
            "lookup_type" => {
                self.refer_to_looked_up(left.node);
                None
            }
            // What stands around it takes no value from a type.
            "member_expression" | "call_expression" if is_type(left.node, around) => {
                let role = self.roles.entry(left.node.id());
                role.or_insert(ReferenceRole::Type);
                self.value(left);
                None
            }
            "assignment_pattern" | "object_assignment_pattern" => {
                if let Some(value) = values::taken(left, "right") {
                    self.defaults.insert(left.node.id(), value.term);
                }
                None
            }
            "identifier" => self.identifier(left, above),
            "shorthand_property_identifier" => {
                let value = self.identifier(left, above);
                self.settle(left.node, value.as_ref());
                None
            }
            "property_identifier" => {
                if around.is_some_and(|around| matches!(around.kind(), "jsx_attribute" | "pair")) {
                    self.facts.word(self.source.text(left.node));
                }
                None
            }
            _ => {
                if self.leave_statement(left) {
                    return None;
                }
                let value = self.value(left);
                if left.node.kind() == "assignment_expression" {
                    self.settle(left.node, value.as_ref());
                }
                value
            }
        }
    }

    /// Goes to a name in an object that stands for a member and its value.
    fn meet_shorthand(&mut self, node: Node<'t>, around: Option<Node<'t>>) -> Way<'t> {
        if around.is_some_and(|around| self.passes_on.contains(&around.id())) {
            self.refer_to_passed(node, false);
            self.pass_own(node, self.source.text(node));
            return Way::Past;
        }
        self.enter_shorthand(node, around);
        Way::Into
    }
}
