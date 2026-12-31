//! What a file declares and imports, and which variables each function changes where.
//!
//! A name may stand before its declaration, and a value may come into a loop from its end, so both
//! have to be known before the facts are read.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use tree_sitter::Node;
use yw_code_model::reader::Budget;

use super::names::{Declared, NameKind, Space};
use super::written::{
    is_function, is_inclusion, parameter, reaches_all_variables, root, segments, used, variable,
};
use crate::parts::source::Source;
use crate::parts::walk::{Open, Visitor, Walked, Way, walk};

/// The functions of the language that put values into an array that they are given.
const FILLING: [&str; 3] = ["array_push", "array_unshift", "array_splice"];

/// What is learned of a file before its facts are read.
#[derive(Debug, Default)]
pub(super) struct Outline<'t> {
    /// The parts of the file by namespace; the first is what stands before any is named.
    pub(super) spaces: Vec<Space<'t>>,
    space_of: HashMap<usize, usize>,
    pub(super) declared: Declared<'t>,
    bodies: HashMap<usize, Body<'t>>,
}

/// What a function does to its variables.
#[derive(Debug, Default)]
pub(super) struct Body<'t> {
    /// In the order of the text.
    changes: Vec<(usize, Change<'t>)>,
    /// The variables that something else can change without naming them.
    shared: HashSet<&'t str>,
    /// The variables that are given to a function, with the lower-case name of it and the position.
    passed: Vec<(String, usize, &'t str)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Change<'t> {
    One(&'t str),
    /// Any variable there is.
    All,
}

/// Which parameters of a function are changed with what is given for them.
#[derive(Debug, Default)]
struct Sharing {
    at: HashSet<usize>,
    from: Option<usize>,
}

struct Learning<'t, 's> {
    source: &'s Source<'t>,
    outline: Outline<'t>,
    /// Whether the file declares something for others.
    declares: bool,
    space: usize,
    /// The functions that the walk is in, by their node.
    functions: Vec<usize>,
    /// By the lower-case name of the function or the method.
    sharing: HashMap<String, Sharing>,
}

impl<'t> Outline<'t> {
    /// None when the budget ended first.
    pub(super) fn read(
        root: Node<'t>,
        source: &Source<'t>,
        declares: bool,
        budget: &dyn Budget,
    ) -> Option<Self> {
        let mut learning = Learning {
            source,
            outline: Self {
                spaces: vec![Space::default()],
                ..Self::default()
            },
            declares,
            space: 0,
            functions: vec![root.id()],
            sharing: HashMap::new(),
        };
        match walk(root, &mut learning, budget) {
            Walked::Stopped => None,
            Walked::Whole | Walked::Ended => Some(learning.finish()),
        }
    }

    /// The part of the file that begins with a node.
    pub(super) fn space_of(&self, node: Node<'_>) -> usize {
        self.space_of.get(&node.id()).copied().unwrap_or_default()
    }

    pub(super) fn body(&self, function: Node<'_>) -> Option<&Body<'t>> {
        self.bodies.get(&function.id())
    }
}

impl<'t> Body<'t> {
    /// What is changed within a part of the text, each once.
    pub(super) fn changed_in(&self, range: Range<usize>) -> Vec<Change<'t>> {
        let first = self.changes.partition_point(|(at, _)| *at < range.start);
        let mut seen = HashSet::new();
        self.changes
            .iter()
            .skip(first)
            .take_while(|(at, _)| *at < range.end)
            .map(|(_, change)| *change)
            .filter(|change| seen.insert(*change))
            .collect()
    }

    pub(super) fn is_shared(&self, name: &str) -> bool {
        self.shared.contains(name)
    }
}

impl Sharing {
    fn takes(&self, position: usize) -> bool {
        self.at.contains(&position) || self.from.is_some_and(|from| position >= from)
    }
}

impl<'t> Learning<'t, '_> {
    fn finish(mut self) -> Outline<'t> {
        for name in FILLING {
            let own = self.sharing.entry(name.to_owned()).or_default();
            own.at.insert(0);
        }
        for body in self.outline.bodies.values_mut() {
            for (function, position, name) in std::mem::take(&mut body.passed) {
                let sharing = self.sharing.get(&function);
                if sharing.is_some_and(|sharing| sharing.takes(position)) {
                    body.shared.insert(name);
                }
            }
            body.changes.sort_by_key(|(at, _)| *at);
        }
        self.outline
    }

    fn body(&mut self) -> &mut Body<'t> {
        let function = self.functions.last().copied().unwrap_or_default();
        self.outline.bodies.entry(function).or_default()
    }

    /// Notes that something else can change a variable of the present function.
    fn share(&mut self, node: Node<'t>) {
        self.share_in(self.functions.last().copied(), node);
    }

    fn share_in(&mut self, function: Option<usize>, node: Node<'t>) {
        if let (Some(function), Some(name)) = (function, variable(root(node), self.source)) {
            let body = self.outline.bodies.entry(function).or_default();
            body.shared.insert(name);
        }
    }

    /// Notes what a value is given to, however it is taken apart.
    fn change(&mut self, target: Node<'t>, at: usize) {
        let mut waiting = vec![target];
        while let Some(node) = waiting.pop() {
            let node = root(node);
            match node.kind() {
                "variable_name" => {
                    if let Some(name) = variable(node, self.source) {
                        self.body().changes.push((at, Change::One(name)));
                    }
                }
                "dynamic_variable_name" => self.body().changes.push((at, Change::All)),
                "list_literal" | "pair" => {
                    let mut cursor = node.walk();
                    waiting.extend(node.named_children(&mut cursor));
                }
                _ => {}
            }
        }
    }

    fn change_fields(&mut self, node: Node<'t>, fields: &[&str]) {
        for field in fields {
            if let Some(target) = node.child_by_field_name(field) {
                self.change(target, node.start_byte());
            }
        }
    }

    fn change_children(&mut self, node: Node<'t>, skipped: usize) {
        let mut cursor = node.walk();
        let targets: Vec<_> = node.named_children(&mut cursor).skip(skipped).collect();
        for target in targets {
            self.change(target, node.start_byte());
        }
    }

    fn declare(&mut self, node: Node<'t>, kind: NameKind) {
        if self.declares
            && let Some(name) = node.child_by_field_name("name")
        {
            self.declare_name(self.source.name(name), kind);
        }
    }

    fn declare_name(&mut self, name: Option<&'t str>, kind: NameKind) {
        if let (Some(name), Some(space)) = (name, self.outline.spaces.get(self.space)) {
            self.outline.declared.add(&space.path, kind, name);
        }
    }

    /// Notes which parameters of a function change what is given for them.
    fn learn_parameters(&mut self, node: Node<'t>) {
        let (Some(name), Some(parameters)) = (
            node.child_by_field_name("name"),
            node.child_by_field_name("parameters"),
        ) else {
            return;
        };
        let mut cursor = parameters.walk();
        let all = parameters.named_children(&mut cursor);
        for (position, own) in all.filter(|own| own.kind() != "comment").enumerate() {
            if parameter(own).is_none_or(|(_, is_shared)| !is_shared) {
                continue;
            }
            let name = self.source.text(name).to_ascii_lowercase();
            let sharing = self.sharing.entry(name).or_default();
            if own.kind() == "variadic_parameter" {
                sharing.from = Some(position);
            } else {
                sharing.at.insert(position);
            }
        }
    }

    /// Notes the variables that a call gives to a function whose name is written.
    fn learn_arguments(&mut self, node: Node<'t>, call: Node<'t>) {
        let field = if call.kind() == "function_call_expression" {
            "function"
        } else {
            "name"
        };
        let Some(function) = call.child_by_field_name(field) else {
            return;
        };
        let function = self.source.text(function);
        let name = function.rsplit('\\').next().unwrap_or(function);
        let mut cursor = node.walk();
        let arguments = node.named_children(&mut cursor);
        let given: Vec<_> = arguments
            .filter(|own| own.kind() == "argument")
            .enumerate()
            .filter_map(|(position, own)| {
                let own = root(own.named_child(0)?);
                Some((position, variable(own, self.source)?))
            })
            .collect();
        for (position, own) in given {
            let passed = (name.to_ascii_lowercase(), position, own);
            self.body().passed.push(passed);
        }
    }

    fn enter_namespace(&mut self, node: Node<'t>) {
        let name = node.child_by_field_name("name");
        let path = name.map_or_else(Vec::new, |name| segments(self.source.text(name)));
        self.space = self.outline.spaces.len();
        self.outline.spaces.push(Space::of(path));
        self.outline.space_of.insert(node.id(), self.space);
    }

    fn learn(&mut self, node: Node<'t>, above: &str) {
        let at = node.start_byte();
        match node.kind() {
            "namespace_definition" => self.enter_namespace(node),
            "namespace_use_declaration" => {
                for own in used(node, self.source) {
                    if let Some(space) = self.outline.spaces.get_mut(self.space) {
                        space.import(own.kind, own.name, own.path);
                    }
                }
            }
            "class_declaration"
            | "interface_declaration"
            | "trait_declaration"
            | "enum_declaration" => self.declare(node, NameKind::Class),
            "function_definition" => {
                self.declare(node, NameKind::Function);
                self.learn_parameters(node);
            }
            "method_declaration" => self.learn_parameters(node),
            "simple_parameter" | "variadic_parameter" | "property_promotion_parameter" => {
                if let Some((own, true)) = parameter(node) {
                    self.share(own);
                }
            }
            "assignment_expression" | "augmented_assignment_expression" => {
                self.change_fields(node, &["left"]);
            }
            "reference_assignment_expression" => {
                self.change_fields(node, &["left"]);
                for side in ["left", "right"] {
                    if let Some(side) = node.child_by_field_name(side) {
                        self.share(side);
                    }
                }
            }
            "update_expression" => self.change_fields(node, &["argument"]),
            "catch_clause" => self.change_fields(node, &["name"]),
            "static_variable_declaration" => {
                if let Some(name) = node.child_by_field_name("name") {
                    self.share(name);
                }
            }
            "global_declaration" => {
                self.change_children(node, 0);
                let mut cursor = node.walk();
                let names: Vec<_> = node.named_children(&mut cursor).collect();
                // Each is one variable of the function and of the file.
                let file = self.functions.first().copied();
                for name in names {
                    self.share(name);
                    self.share_in(file, name);
                }
            }
            "unset_statement" => self.change_children(node, 0),
            "foreach_statement" => self.learn_foreach(node),
            "by_ref" => {
                self.share(node);
                if above == "anonymous_function_use_clause" {
                    // It is one variable of both functions.
                    let around = self.functions.iter().rev().nth(1).copied();
                    self.share_in(around, node);
                }
            }
            "argument" => {
                if node.child_by_field_name("reference_modifier").is_some() {
                    let last = u32::try_from(node.named_child_count()).unwrap_or(1);
                    if let Some(own) = node.named_child(last.saturating_sub(1)) {
                        self.share(own);
                    }
                }
            }
            "function_call_expression" => {
                let function = node.child_by_field_name("function");
                if function.is_some_and(|own| reaches_all_variables(self.source.text(own))) {
                    self.body().changes.push((at, Change::All));
                }
            }
            kind if is_inclusion(kind) => self.body().changes.push((at, Change::All)),
            _ => {}
        }
    }

    /// What the values of a collection are given to, and the collection itself when they are
    /// changed in it.
    fn learn_foreach(&mut self, node: Node<'t>) {
        let mut cursor = node.walk();
        let children: Vec<_> = node
            .named_children(&mut cursor)
            .filter(|child| child.kind() != "comment")
            .take(2)
            .collect();
        let [collection, target] = children.as_slice() else {
            return;
        };
        self.change(*target, node.start_byte());
        let is_changed = |own: Node<'_>| own.kind() == "by_ref";
        let mut cursor = target.walk();
        if is_changed(*target) || target.named_children(&mut cursor).any(is_changed) {
            self.share(*collection);
        }
    }
}

impl<'t> Visitor<'t> for Learning<'t, '_> {
    type Gives = ();

    fn enter(
        &mut self,
        node: Node<'t>,
        _field: Option<&'t str>,
        above: Option<&Open<'t, ()>>,
    ) -> Way<'t> {
        if !node.is_named() {
            return Way::Past;
        }
        let around = above.map_or("", |above| above.node.kind());
        if node.kind() == "arguments"
            && let Some(above) = above
        {
            self.learn_arguments(node, above.node);
        }
        // A constant of the file, and not one of a class.
        if node.kind() == "const_declaration"
            && !matches!(around, "declaration_list" | "enum_declaration_list")
            && self.declares
        {
            let mut cursor = node.walk();
            let elements = node.named_children(&mut cursor);
            let names: Vec<_> = elements
                .filter(|own| own.kind() == "const_element")
                .filter_map(|own| own.named_child(0))
                .collect();
            for name in names {
                self.declare_name(self.source.name(name), NameKind::Constant);
            }
        }
        if is_function(node.kind()) {
            self.functions.push(node.id());
        }
        self.learn(node, around);
        Way::Into
    }

    fn leave(&mut self, left: Open<'t, ()>, _above: Option<&Open<'t, ()>>) -> Option<()> {
        if is_function(left.node.kind()) {
            self.functions.pop();
        }
        // A namespace in braces ends with them.
        if left.node.kind() == "namespace_definition"
            && left.node.child_by_field_name("body").is_some()
        {
            self.space = 0;
        }
        None
    }
}
