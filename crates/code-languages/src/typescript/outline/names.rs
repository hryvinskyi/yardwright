//! What the blocks of a file declare.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use tree_sitter::Node;
use yw_code_model::names::Directory;

use super::changes::{Event, Steps};
use super::offers::Offers;
use super::{Binding, BindingId, Kind, Outline, Space};
use crate::parts::limits::{MOST_SEGMENTS, is_name};
use crate::parts::source::Source;
use crate::parts::walk::{Open, Visitor, Way};
use crate::typescript::comments::typedefs;
use crate::typescript::written::{
    first_child, inner, is_class, is_declared_function, is_function, literal, module_taken,
    named_children, names_in, parameter,
};

/// A block that the walk is in.
pub(super) struct Block<'t> {
    node: usize,
    range: Range<usize>,
    /// By whether they are types.
    names: HashMap<(bool, &'t str), BindingId>,
    is_function: bool,
    /// The namespace that it is the body of.
    space: Option<usize>,
    /// Whether what is declared here now is there for other files.
    pub(super) exports: bool,
}

/// The way through a file that learns its names.
pub(super) struct Learning<'t, 's> {
    pub(super) source: &'s Source<'t>,
    pub(super) directory: &'s Directory,
    /// Whether comments state types.
    hears: bool,
    outline: Outline<'t>,
    pub(super) open: Vec<Block<'t>>,
    /// The spaces that the walk is in.
    spaces: Vec<usize>,
    functions: usize,
    steps: Steps<'t>,
    /// How many statements and values the walk is in that may be left out when the code runs.
    choices: usize,
    /// How many declarations without a body of their own the walk is in.
    ambient: usize,
    /// The names that a list or an assignment passes to other files as they are.
    pub(super) passed: HashSet<&'t str>,
    pub(super) offers: Offers<'t>,
}

impl<'t, 's> Learning<'t, 's> {
    pub(super) fn new(source: &'s Source<'t>, directory: &'s Directory, hears: bool) -> Self {
        Self {
            source,
            directory,
            hears,
            outline: Outline {
                spaces: vec![Space {
                    path: Some(Vec::new()),
                    ..Space::default()
                }],
                ..Outline::default()
            },
            open: Vec::new(),
            spaces: vec![0],
            functions: 0,
            steps: Steps::default(),
            choices: 0,
            ambient: 0,
            passed: HashSet::new(),
            offers: Offers::default(),
        }
    }

    pub(super) fn finish(mut self) -> Outline<'t> {
        let first = self.outline.spaces.first();
        let own = first.into_iter().flat_map(|space| &space.names);
        let passed: Vec<_> = own
            .filter(|((_, name), _)| self.passed.contains(name) && !self.offers.is_open(name))
            .map(|(_, id)| *id)
            .collect();
        for id in passed {
            if let Some(own) = self.outline.bindings.get_mut(id) {
                own.is_exported = true;
            }
        }
        for own in &self.outline.bindings {
            let is_found = match own.kind {
                Kind::Import(_) | Kind::Parameter(_) | Kind::Hidden => false,
                Kind::Variable => own.is_item,
                Kind::Function
                | Kind::Class
                | Kind::Interface
                | Kind::Alias
                | Kind::Enum
                | Kind::Namespace(_)
                | Kind::Said => true,
            };
            if is_found {
                *self.outline.namesakes.entry(own.name).or_default() += 1;
            }
        }
        let outline = &mut self.outline;
        let (changes, captures) = self.steps.settle(&mut outline.bindings, &outline.blocks);
        outline.changes = changes;
        outline.captures = captures;
        outline.offers = self.offers;
        self.outline
    }

    /// Whether the walk is in no function.
    pub(super) const fn is_at_top(&self) -> bool {
        self.functions == 1
    }

    /// Whether nothing keeps from running what stands here, once the code around it does.
    pub(super) const fn is_certain(&self) -> bool {
        self.choices == 0
    }

    /// Whether the file declares a value of this name that is seen from here.
    pub(super) fn is_declared(&self, name: &str) -> bool {
        let mut open = self.open.iter();
        open.any(|block| block.names.contains_key(&(false, name)))
    }

    fn enter_block(&mut self, node: Node<'t>, space: Option<usize>) {
        let function = (self.open.is_empty() || is_function(node.kind()))
            .then(|| is_declared_function(node.kind()));
        self.steps.enter(node.id(), function);
        self.functions += usize::from(function.is_some());
        self.spaces.extend(space);
        self.open.push(Block {
            node: node.id(),
            range: node.byte_range(),
            names: HashMap::new(),
            is_function: function.is_some(),
            space,
            exports: space.is_some_and(|space| space > 0) && self.ambient > 0,
        });
    }

    fn leave_block(&mut self) {
        let Some(block) = self.open.pop() else { return };
        self.steps.leave();
        self.functions -= usize::from(block.is_function);
        if block.space.is_some() {
            self.spaces.pop();
        }
        let mut own: Vec<BindingId> = block.names.values().copied().collect();
        own.sort_unstable();
        own.dedup();
        if let Some(space) = block.space.and_then(|own| self.outline.spaces.get_mut(own)) {
            space.names.extend(block.names);
        }
        if !own.is_empty() {
            self.outline.blocks.insert(block.node, own);
        }
    }

    /// Declares a name in the innermost block, or in the innermost function.
    pub(super) fn declare(
        &mut self,
        name: &'t str,
        kind: Kind<'t>,
        node: Node<'t>,
        is_hoisted: bool,
    ) {
        self.declare_with(name, kind, node, (None, None), is_hoisted);
    }

    fn declare_with(
        &mut self,
        name: &'t str,
        kind: Kind<'t>,
        node: Node<'t>,
        (value, annotation): (Option<Node<'t>>, Option<Node<'t>>),
        is_hoisted: bool,
    ) {
        let id = self.outline.bindings.len();
        let depth = self.functions;
        let Some(block) = self
            .open
            .iter_mut()
            .rev()
            .find(|block| !is_hoisted || block.is_function || block.space.is_some())
        else {
            return;
        };
        let own = Binding {
            name,
            is_item: block.space.is_some(),
            space: self.spaces.last().copied().unwrap_or_default(),
            is_exported: block.exports,
            kind,
            node,
            value,
            annotation,
            is_changed: false,
            is_shared: false,
            seen: block.range.clone(),
            depth,
            beside: None,
        };
        let known = block.names.get(&(false, name)).copied();
        if let Some(known) = known
            && let Some(binding) = self.outline.bindings.get_mut(known)
            && binding.joins(&own)
        {
            if binding.is_type() {
                block.names.entry((true, name)).or_insert(known);
            }
            return;
        }
        let mut is_new = false;
        for is_type in [false, true] {
            if if is_type {
                !own.is_type()
            } else {
                !own.is_value()
            } {
                continue;
            }
            match block.names.entry((is_type, name)) {
                Entry::Vacant(place) => {
                    place.insert(id);
                    is_new = true;
                }
                Entry::Occupied(known) => {
                    // A variable may be declared again, and is then given another value.
                    let known = self.outline.bindings.get_mut(*known.get());
                    if let Some(known) = known.filter(|_| !is_type) {
                        known.is_changed |= value.is_some();
                        known.is_exported |= own.is_exported;
                    }
                }
            }
        }
        if is_new {
            self.outline.bindings.push(own);
        }
    }

    fn learn(&mut self, node: Node<'t>, field: Option<&str>, above: Option<Node<'t>>) {
        let around = above.map_or("", |above| above.kind());
        let name = || node.child_by_field_name("name");
        match node.kind() {
            "import_statement" => self.learn_import(node),
            "import_alias" => {
                if let Some(own) = first_child(node) {
                    self.declare(self.source.text(own), Kind::Hidden, node, false);
                }
            }
            "export_statement" => {
                self.learn_export(node);
            }
            "variable_declarator" => self.learn_variable(node, above),
            "function_declaration" | "generator_function_declaration" | "function_signature" => {
                // Its name belongs to the block around it, which is no longer the innermost.
                if let Some(own) = name() {
                    self.declare_outside(self.source.text(own), Kind::Function, node);
                }
            }
            "class_declaration" | "abstract_class_declaration" => {
                if let Some(own) = name() {
                    self.declare_outside(self.source.text(own), Kind::Class, node);
                }
            }
            "class" | "function_expression" | "generator_function" => {
                if let Some(own) = name() {
                    self.declare(self.source.text(own), Kind::Hidden, node, false);
                }
            }
            "interface_declaration" => {
                if let Some(own) = name() {
                    self.declare_outside(self.source.text(own), Kind::Interface, node);
                }
            }
            "type_alias_declaration" => {
                if let Some(own) = name() {
                    self.declare_outside(self.source.text(own), Kind::Alias, node);
                }
            }
            "enum_declaration" => {
                if let Some(own) = name() {
                    self.declare(self.source.text(own), Kind::Enum, node, false);
                }
            }
            "infer_type" => {
                if let Some(own) = first_child(node) {
                    self.declare(self.source.text(own), Kind::Parameter(None), node, false);
                }
            }
            "mapped_type_clause" => {
                if let Some(own) = name() {
                    self.declare(self.source.text(own), Kind::Parameter(None), node, false);
                }
            }
            "type_parameter" => {
                if let Some(own) = name() {
                    let bound = node.child_by_field_name("constraint");
                    self.declare(self.source.text(own), Kind::Parameter(bound), node, false);
                }
            }
            "formal_parameters" if is_function(around) => {
                for own in named_children(node) {
                    self.learn_parameter(own);
                }
            }
            "identifier" if field == Some("parameter") && around == "arrow_function" => {
                self.learn_parameter(node);
            }
            "for_in_statement" => {
                let Some(left) = node.child_by_field_name("left") else {
                    return;
                };
                let kind = node.child_by_field_name("kind");
                if let Some(kind) = kind {
                    let is_hoisted = self.source.text(kind) == "var";
                    for own in names_in(left) {
                        self.declare(self.source.text(own), Kind::Variable, own, is_hoisted);
                        let at = node.child_by_field_name("body").unwrap_or(node);
                        let given = Event::Given(self.source.text(own), at.start_byte());
                        self.steps.note(given);
                    }
                } else {
                    self.change(left, node.start_byte());
                }
            }
            "catch_clause" => {
                for own in node
                    .child_by_field_name("parameter")
                    .map(names_in)
                    .into_iter()
                    .flatten()
                {
                    self.declare(self.source.text(own), Kind::Variable, own, false);
                }
            }
            "assignment_expression" | "augmented_assignment_expression" => {
                if let Some(left) = node.child_by_field_name("left") {
                    self.change(left, node.start_byte());
                }
                self.learn_passed(node);
            }
            "update_expression" => {
                if let Some(own) = node.child_by_field_name("argument") {
                    self.change(own, node.start_byte());
                }
            }
            "call_expression" => {
                let function = node.child_by_field_name("function");
                if function.is_some_and(|own| self.source.text(own) == "eval") {
                    self.steps.note(Event::AllChanged(node.start_byte()));
                }
                self.learn_gifts(node);
            }
            "identifier" | "shorthand_property_identifier" => {
                self.steps.note(Event::Used(self.source.text(node)));
            }
            "ambient_declaration" => self.ambient += 1,
            _ => {}
        }
    }

    /// Notes what a value is given to, however it is taken apart.
    fn change(&mut self, target: Node<'t>, at: usize) {
        let target = inner(target, self.source);
        for own in names_in(target) {
            self.steps.note(Event::Changed(self.source.text(own), at));
        }
    }

    /// Declares a name whose node is a block itself, in the block around that.
    fn declare_outside(&mut self, name: &'t str, kind: Kind<'t>, node: Node<'t>) {
        let Some(own) = self.open.pop() else { return };
        self.functions -= usize::from(own.is_function);
        self.declare(name, kind, node, false);
        self.functions += usize::from(own.is_function);
        self.open.push(own);
    }

    fn learn_parameter(&mut self, node: Node<'t>) {
        let Some(pattern) = parameter(node) else {
            return;
        };
        let annotation = node
            .child_by_field_name("type")
            .filter(|_| pattern.kind() == "identifier");
        for own in names_in(pattern) {
            let name = self.source.text(own);
            self.declare_with(name, Kind::Variable, node, (None, annotation), false);
        }
    }

    fn learn_variable(&mut self, node: Node<'t>, above: Option<Node<'t>>) {
        let Some(name) = node.child_by_field_name("name") else {
            return;
        };
        let value = node.child_by_field_name("value");
        let annotation = node.child_by_field_name("type");
        let is_hoisted = above.is_some_and(|above| above.kind() == "variable_declaration");
        if let Some(module) = value.and_then(|value| module_taken(value, self.source)) {
            self.learn_required(node, name, module, is_hoisted);
            return;
        }
        let given = if name.kind() == "identifier" {
            (value, annotation)
        } else {
            (None, None)
        };
        for own in names_in(name) {
            let text = self.source.text(own);
            self.declare_with(text, Kind::Variable, node, given, is_hoisted);
            if value.is_some() {
                self.steps.note(Event::Given(text, node.start_byte()));
            }
        }
    }

    /// The number of the namespace that a block is the body of. Its names are declared one by one,
    /// `A` and in it `B` for `A.B`.
    fn enter_space(&mut self, node: Node<'t>) -> usize {
        let name = node.child_by_field_name("name");
        let written = name.map_or("", |name| {
            literal(name, self.source).map_or_else(|| self.source.text(name), |own| own.text)
        });
        let is_text = name.is_some_and(|name| name.kind() == "string");
        let names: Vec<&str> = if is_text {
            vec![written]
        } else {
            written.split('.').map(str::trim).collect()
        };
        let mut space = self.spaces.last().copied().unwrap_or_default();
        for (at, own) in names.into_iter().enumerate() {
            let known = self.outline.space_of_name(space, own);
            let next = known.unwrap_or_else(|| self.add_space(space, own));
            if at == 0 {
                self.declare(own, Kind::Namespace(next), node, false);
            }
            space = next;
        }
        space
    }

    fn add_space(&mut self, above: usize, name: &'t str) -> usize {
        let around = self.outline.spaces.get(above);
        let path = around.and_then(|around| around.path.as_ref());
        let path = path
            .filter(|path| path.len() < MOST_SEGMENTS && is_name(name))
            .map(|path| [path.as_slice(), &[name]].concat());
        let own = self.outline.spaces.len();
        self.outline.spaces.push(Space {
            path,
            names: HashMap::new(),
        });
        self.outline.inner.insert((above, name), own);
        own
    }
}

impl Binding<'_> {
    /// Takes in another declaration of the name when one of the two is a namespace that adds to the
    /// other one. The name stands for that other one then, whichever is written first.
    fn joins(&mut self, other: &Self) -> bool {
        let is_added_to =
            |own: &Self| matches!(own.kind, Kind::Class | Kind::Function | Kind::Enum);
        if let Kind::Namespace(space) = other.kind
            && is_added_to(self)
        {
            self.beside = Some(space);
        } else if let Kind::Namespace(space) = self.kind
            && is_added_to(other)
        {
            self.kind = other.kind.clone();
            self.node = other.node;
            self.beside = Some(space);
        } else {
            return false;
        }
        self.is_exported |= other.is_exported;
        true
    }
}

/// Whether a node begins a block with names of its own.
fn is_block(kind: &str) -> bool {
    is_function(kind)
        || is_class(kind)
        || matches!(
            kind,
            "program"
                | "statement_block"
                | "interface_declaration"
                | "type_alias_declaration"
                | "function_type"
                | "call_signature"
                | "construct_signature"
                | "constructor_type"
                | "for_statement"
                | "for_in_statement"
                | "catch_clause"
                | "switch_body"
        )
}

/// Whether something in a node may be left out when the code runs.
fn is_choice(node: Node<'_>) -> bool {
    match node.kind() {
        "if_statement" | "switch_statement" | "for_statement" | "for_in_statement"
        | "while_statement" | "do_statement" | "try_statement" | "ternary_expression" => true,
        "binary_expression" => node
            .child_by_field_name("operator")
            .is_some_and(|own| matches!(own.kind(), "&&" | "||" | "??")),
        _ => false,
    }
}

impl<'t> Visitor<'t> for Learning<'t, '_> {
    type Gives = ();

    fn enter(
        &mut self,
        node: Node<'t>,
        field: Option<&'t str>,
        above: Option<&Open<'t, ()>>,
    ) -> Way<'t> {
        if !node.is_named() {
            return Way::Past;
        }
        if node.kind() == "comment" {
            if self.hears {
                for name in typedefs(node, self.source) {
                    self.declare_in_file(name, node);
                }
            }
            return Way::Past;
        }
        let above = above.map(|above| above.node);
        let is_space = matches!(node.kind(), "internal_module" | "module");
        if is_space && let Some(body) = node.child_by_field_name("body") {
            let space = self.enter_space(node);
            self.outline.space_of.insert(body.id(), space);
        } else if node.kind() == "statement_block"
            && above.is_some_and(|above| above.kind() == "ambient_declaration")
        {
            // `declare global` adds to what every file sees.
            let space = self.spaces.last().copied().unwrap_or_default();
            self.outline.space_of.insert(node.id(), space);
        }
        if is_block(node.kind()) || above.is_none() {
            let space = if above.is_none() {
                Some(0)
            } else {
                self.outline.space_of(node)
            };
            self.enter_block(node, space);
        }
        self.choices += usize::from(is_choice(node));
        self.learn(node, field, above);
        Way::Into
    }

    fn leave(&mut self, left: Open<'t, ()>, above: Option<&Open<'t, ()>>) -> Option<()> {
        match left.node.kind() {
            "export_statement" => {
                if let Some(block) = self.open.last_mut() {
                    block.exports = block.space.is_some_and(|own| own > 0) && self.ambient > 0;
                }
            }
            "ambient_declaration" => self.ambient -= 1,
            _ => {}
        }
        self.choices -= usize::from(is_choice(left.node));
        if is_block(left.node.kind()) || above.is_none() {
            self.leave_block();
        }
        None
    }
}

impl<'t> Learning<'t, '_> {
    /// Declares a type of a comment, which all of the file sees.
    fn declare_in_file(&mut self, name: &'t str, node: Node<'t>) {
        let inner: Vec<_> = self.open.drain(1..).collect();
        self.declare(name, Kind::Said, node, false);
        self.open.extend(inner);
    }
}
