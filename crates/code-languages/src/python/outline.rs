//! What the blocks of a file bind, and what it changes where.
//!
//! A name that a function gives a value anywhere is its own in all of it, and a name of a module may
//! be declared behind the place that uses it. Both have to be known before the facts are read.

mod anew;
mod captures;
mod carried;
mod changes;
mod classes;
mod exports;
mod given;
mod imports;
mod names;
mod objects;

use anew::Anew;
use carried::Carrying;
pub(super) use classes::{FieldSite, Shape, parameter_name};
pub(super) use imports::taken;
pub(super) use names::{Block, Bound, Imported, Kind};
use names::{Given, What};

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use tree_sitter::Node;
use yw_code_model::facts::ModuleRef;
use yw_code_model::reader::Budget;

use super::standing::{Standing, Under};
use super::written::{File, only, parts};
use crate::parts::source::Source;
use crate::parts::walk::{Open, Visitor, Walked, Way, walk};

/// The names that a file has for its star imports.
#[derive(Debug)]
pub(super) struct Glob {
    pub(super) at: usize,
    pub(super) module: ModuleRef,
    /// The parts around it that run only sometimes.
    pub(super) under: Vec<Under>,
}

/// What a file binds.
#[derive(Debug, Default)]
pub(super) struct Outline<'t> {
    blocks: HashMap<usize, Block<'t>>,
    classes: HashMap<usize, Shape<'t>>,
    /// The star imports of the module, in the order of the text.
    pub(super) globs: Vec<Glob>,
    /// The names that `__all__` lists, when it does so with texts alone.
    pub(super) listed: Option<HashSet<&'t str>>,
    is_computed: bool,
    /// The modules that `import` statements name, by their dotted names.
    pub(super) submodules: HashSet<String>,
    /// The attributes that are given values, by the name of what they are of.
    pub(super) patched: HashMap<&'t str, HashSet<&'t str>>,
    /// The bases that the classes of a name name by a name alone.
    bases: HashMap<&'t str, Vec<&'t str>>,
    /// Where the module gives which name something else, in the order of the text.
    anew: Vec<Anew<'t>>,
    /// How often each name is that of a function or a class.
    definitions: HashMap<&'t str, u32>,
    /// The type variables, each with what bounds it.
    pub(super) type_variables: HashMap<&'t str, Option<Node<'t>>>,
    /// Where each statement starts, and in how many blocks it stands.
    pub(super) shape: Vec<(usize, u32)>,
}

impl<'t> Outline<'t> {
    /// What the tree of a file binds; none when the budget ended first.
    pub(super) fn read(
        root: Node<'t>,
        source: &Source<'t>,
        file: &File,
        budget: &dyn Budget,
    ) -> Option<Self> {
        let mut reading = Reading {
            source,
            file,
            outline: Self::default(),
            open: Vec::new(),
            carrying: Carrying::default(),
            standing: Standing::default(),
            depth: 0,
        };
        if walk(root, &mut reading, budget) == Walked::Stopped {
            return None;
        }
        reading.settle_handed();
        let mut outline = reading.outline;
        for block in outline.blocks.values_mut() {
            block.changes.sort_by_key(|(at, _)| *at);
            block.handed.sort_unstable();
        }
        Some(outline)
    }

    pub(super) fn block(&self, node: usize) -> Option<&Block<'t>> {
        self.blocks.get(&node)
    }

    pub(super) fn class(&self, node: usize) -> Option<&Shape<'t>> {
        self.classes.get(&node)
    }

    /// The names that are given values within a part of a block.
    pub(super) fn changed_in(&self, block: usize, range: Range<usize>) -> Vec<Cow<'t, str>> {
        let Some(changes) = self.blocks.get(&block).map(|block| &block.changes) else {
            return Vec::new();
        };
        let start = changes.partition_point(|(at, _)| *at < range.start);
        let inside = changes.iter().skip(start);
        let inside = inside.take_while(|(at, _)| *at < range.end);
        let mut seen = HashSet::new();
        inside
            .filter(|(_, name)| seen.insert(name.as_ref()))
            .map(|(_, name)| name.clone())
            .collect()
    }

    /// Whether a part of a block hands the object of the method around it to other code.
    pub(super) fn is_handed_in(&self, block: usize, range: Range<usize>) -> bool {
        self.blocks.get(&block).is_some_and(|own| {
            let start = own.handed.partition_point(|at| *at < range.start);
            own.handed.get(start).is_some_and(|at| *at < range.end)
        })
    }

    /// The names of the bases of the classes of a name.
    pub(super) fn bases_of(&self, class: &str) -> &[&'t str] {
        self.bases.get(class).map_or(&[], Vec::as_slice)
    }

    /// Whether no other function or class of the file has this name.
    pub(super) fn is_only(&self, name: &str) -> bool {
        self.definitions.get(name) == Some(&1)
    }
}

struct Reading<'s, 't> {
    source: &'s Source<'t>,
    file: &'s File,
    outline: Outline<'t>,
    /// The blocks that the walk is inside of, each by its node.
    open: Vec<usize>,
    /// What methods hand on that may change their objects.
    carrying: Carrying<'t>,
    standing: Standing,
    /// How many indented blocks are around the present node.
    depth: u32,
}

impl<'t> Reading<'_, 't> {
    fn text(&self, node: Node<'_>) -> &'t str {
        self.source.text(node)
    }

    fn current(&self) -> Option<&Block<'t>> {
        self.outline.blocks.get(self.open.last()?)
    }

    fn is_at_module(&self) -> bool {
        self.open.len() == 1
    }
}

impl<'t> Visitor<'t> for Reading<'_, 't> {
    type Gives = ();

    fn enter(
        &mut self,
        node: Node<'t>,
        field: Option<&'t str>,
        above: Option<&Open<'t, ()>>,
    ) -> Way<'t> {
        let above = above.map(|above| above.node);
        let kind = node.kind();
        if node.is_named()
            && kind != "comment"
            && above.is_some_and(|above| matches!(above.kind(), "module" | "block"))
        {
            self.outline.shape.push((node.start_byte(), self.depth));
        }
        if self.is_at_module() {
            self.standing.enter(node, above, self.source);
        }
        match kind {
            "module" => self.open_block(node, Kind::Module, ""),
            "block" => self.depth = self.depth.saturating_add(1),
            "function_definition" => self.function(node, above),
            "class_definition" => self.class_definition(node),
            "decorated_definition" => self.handed_to_decorators(node),
            "type_alias_statement" => self.type_alias(node),
            // What stands behind a dot or before the value of an argument is no name of its own.
            "identifier"
                if field != Some("attribute")
                    && !(field == Some("name")
                        && above.is_some_and(|above| above.kind() == "keyword_argument")) =>
            {
                self.named(node);
            }
            "lambda" => self.open_block(node, Kind::Lambda, ""),
            "list_comprehension"
            | "set_comprehension"
            | "dictionary_comprehension"
            | "generator_expression" => self.open_block(node, Kind::Comprehension, ""),
            "parameters" | "lambda_parameters" => {
                for parameter in parts(node) {
                    if let Some(name) = parameter_name(parameter) {
                        let own = self.text(name);
                        self.bind(own, What::Value(Given::Anything), name.start_byte());
                    }
                }
            }
            "assignment" => self.assignment(node),
            "augmented_assignment" => {
                if let Some(left) = node.child_by_field_name("left") {
                    if self.text(left) == "__all__" && self.is_at_module() {
                        self.list_names(node.child_by_field_name("right"), false);
                    }
                    self.targets(left, node);
                }
            }
            "call" => {
                let function = node.child_by_field_name("function");
                let function = function.map_or("", |function| self.text(function));
                if matches!(function, "setattr" | "delattr") {
                    self.written_by_name(node);
                }
                self.checked_by_call(node, function);
                self.handed(node);
                if self.is_at_module() && matches!(function, "__all__.append" | "__all__.extend") {
                    let arguments = node.child_by_field_name("arguments");
                    let first = arguments.and_then(only);
                    self.list_names(first, function == "__all__.append");
                }
            }
            "attribute"
                if above.is_some_and(|above| {
                    matches!(
                        above.kind(),
                        "if_statement"
                            | "elif_clause"
                            | "while_statement"
                            | "if_clause"
                            | "assert_statement"
                            | "conditional_expression"
                            | "boolean_operator"
                            | "not_operator"
                            | "comparison_operator"
                            | "parenthesized_expression"
                    )
                }) =>
            {
                self.checked(node);
            }
            "delete_statement" => self.removals(node),
            "for_statement" | "for_in_clause" => {
                if let Some(left) = node.child_by_field_name("left") {
                    self.targets(left, node);
                }
            }
            "as_pattern_target" => self.targets(node, node),
            "named_expression" => {
                if let Some(name) = node.child_by_field_name("name") {
                    let own = self.text(name);
                    // What a comprehension assigns this way is a variable of what is around it.
                    let block = self.open.iter().rev().find(|block| {
                        let own = self.outline.blocks.get(block);
                        own.is_some_and(|own| own.kind != Kind::Comprehension)
                    });
                    if let Some(block) = block.copied() {
                        self.give_at(block, own, name.start_byte(), Given::Anything, node);
                    }
                    if let Some(value) = node.child_by_field_name("value") {
                        self.holds(own, value);
                    }
                }
            }
            "case_pattern" => {
                self.captures(node);
                return Way::Past;
            }
            "import_statement" | "import_from_statement" => {
                self.import(node);
                return Way::Past;
            }
            "global_statement" => self.global(node),
            "nonlocal_statement" => self.nonlocal(node),
            _ => {}
        }
        Way::Into
    }

    fn leave(&mut self, left: Open<'t, ()>, _above: Option<&Open<'t, ()>>) -> Option<()> {
        if left.node.kind() == "block" {
            self.depth = self.depth.saturating_sub(1);
        }
        self.standing.leave(left.node);
        if self.open.last() == Some(&left.node.id()) {
            self.open.pop();
            self.leave_code(left.node.id());
        }
        None
    }
}
