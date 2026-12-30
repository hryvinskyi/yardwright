//! What a file declares, block by block, and which variables each function changes where.
//!
//! A name may stand before its declaration, a value may come into a loop from its end, and a function
//! may change a variable of the one around it. So the tree is gone through once for the names, and
//! then what is done to them is held against the blocks that they are seen from.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::mem::take;
use std::ops::Range;

use tree_sitter::Node;
use yw_code_model::facts::ModuleRef;
use yw_code_model::names::Directory;
use yw_code_model::reader::Budget;

use super::comments::typedefs;
use super::modules::module_named;
use super::written::{
    Holds, Passed, child_of, has_token, holds, inner, is_class, is_declared_function, is_function,
    literal, member_name, module_taken, named_children, names_in, parameter, passed, plain,
};
use crate::parts::limits::{MOST_SEGMENTS, is_name};
use crate::parts::source::Source;
use crate::parts::walk::{Open, Visitor, Walked, Way, walk};

/// Where a binding stands among those of the file.
pub(super) type BindingId = usize;

/// What a name stands for in a block.
#[derive(Debug)]
pub(super) struct Binding<'t> {
    pub(super) name: &'t str,
    pub(super) kind: Kind<'t>,
    /// Whether it belongs to the file or to a namespace, and not to a function or a block.
    pub(super) is_item: bool,
    /// The namespace that it stands in.
    pub(super) space: usize,
    pub(super) is_exported: bool,
    /// What declares it.
    pub(super) node: Node<'t>,
    /// What it is given where it is declared.
    pub(super) value: Option<Node<'t>>,
    pub(super) annotation: Option<Node<'t>>,
    /// Whether it is given another value later.
    pub(super) is_changed: bool,
    /// Whether another function than its own gives it one.
    pub(super) is_shared: bool,
    /// The part of the text that sees it.
    seen: Range<usize>,
    /// How many functions are around it.
    pub(super) depth: usize,
}

#[derive(Debug, Clone)]
pub(super) enum Kind<'t> {
    Variable,
    Function,
    Class,
    Interface,
    Alias,
    Enum,
    /// With the number of its space.
    Namespace(usize),
    Import(Imported<'t>),
    /// A type parameter, with what its arguments stand under.
    Parameter(Option<Node<'t>>),
    /// A type that only a comment states.
    Said,
    /// Something that no fact can name.
    Hidden,
}

/// What an import takes in.
#[derive(Debug, Clone)]
pub(super) struct Imported<'t> {
    pub(super) module: Option<ModuleRef>,
    pub(super) what: What<'t>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum What<'t> {
    Named(&'t str),
    /// All names of the module, as members.
    Whole,
    /// Whatever `require` gives: all names of the module, or the one thing that it consists of.
    Required,
}

/// A namespace of the file; the first is the file itself.
#[derive(Debug, Default)]
pub(super) struct Space<'t> {
    /// None when it lies deeper than a path may be long.
    pub(super) path: Option<Vec<&'t str>>,
    /// What it holds, by whether it is a type and by its name.
    names: HashMap<(bool, &'t str), BindingId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Change {
    One(BindingId),
    /// Any variable there is.
    All,
}

/// What is learned of a file before its facts are read.
#[derive(Debug, Default)]
pub(super) struct Outline<'t> {
    pub(super) bindings: Vec<Binding<'t>>,
    pub(super) spaces: Vec<Space<'t>>,
    /// The names of each block, by its node.
    blocks: HashMap<usize, Vec<BindingId>>,
    /// The namespace that begins with a node.
    space_of: HashMap<usize, usize>,
    /// The namespaces inside others, by the one around them.
    inner: HashMap<(usize, &'t str), usize>,
    /// What each function changes, by its node, in the order of the text.
    changes: HashMap<usize, Vec<(usize, Change)>>,
    /// The variables of the functions around it that a function names which can run at any time.
    captured: HashMap<usize, HashSet<BindingId>>,
    /// How many things are declared by each name that a search in the file would find.
    namesakes: HashMap<&'t str, usize>,
}

/// Something that is done to a name.
#[derive(Debug, Clone, Copy)]
enum Event<'t> {
    Enter(usize),
    Leave,
    /// It is given the value of its declaration, which may run again.
    Given(&'t str, usize),
    Changed(&'t str, usize),
    AllChanged(usize),
    Used(&'t str),
}

/// A block that the walk is in.
struct Block<'t> {
    node: usize,
    range: Range<usize>,
    /// By whether they are types.
    names: HashMap<(bool, &'t str), BindingId>,
    is_function: bool,
    /// The namespace that it is the body of.
    space: Option<usize>,
    /// Whether what is declared here now is there for other files.
    exports: bool,
}

struct Learning<'t, 's> {
    source: &'s Source<'t>,
    directory: &'s Directory,
    /// Whether comments state types.
    hears: bool,
    outline: Outline<'t>,
    open: Vec<Block<'t>>,
    /// The spaces that the walk is in.
    spaces: Vec<usize>,
    functions: usize,
    events: Vec<Event<'t>>,
    /// By the number that the events give them: the node, and whether it is a function that can run
    /// before its line is reached. None for what is no function.
    entered: Vec<(usize, Option<bool>)>,
    /// How many declarations without a body of their own the walk is in.
    ambient: usize,
    /// The names that a list or an assignment passes to other files.
    passed: HashSet<&'t str>,
}

impl<'t> Outline<'t> {
    /// None when the budget ended first.
    pub(super) fn read(
        root: Node<'t>,
        source: &Source<'t>,
        directory: &Directory,
        hears: bool,
        budget: &dyn Budget,
    ) -> Option<Self> {
        let mut learning = Learning {
            source,
            directory,
            hears,
            outline: Self {
                spaces: vec![Space {
                    path: Some(Vec::new()),
                    ..Space::default()
                }],
                ..Self::default()
            },
            open: Vec::new(),
            spaces: vec![0],
            functions: 0,
            events: Vec::new(),
            entered: Vec::new(),
            ambient: 0,
            passed: HashSet::new(),
        };
        match walk(root, &mut learning, budget) {
            Walked::Stopped => None,
            Walked::Whole | Walked::Ended => Some(learning.finish()),
        }
    }

    pub(super) fn binding(&self, id: BindingId) -> Option<&Binding<'t>> {
        self.bindings.get(id)
    }

    /// The names of the block that begins with a node.
    pub(super) fn block(&self, node: Node<'_>) -> &[BindingId] {
        self.blocks
            .get(&node.id())
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// The namespace that begins with a node.
    pub(super) fn space_of(&self, node: Node<'_>) -> Option<usize> {
        self.space_of.get(&node.id()).copied()
    }

    /// Something that a namespace holds.
    pub(super) fn held(&self, space: usize, is_type: bool, name: &str) -> Option<BindingId> {
        let names = &self.spaces.get(space)?.names;
        // What a type and a value share is found as either.
        let own = names.get(&(is_type, name));
        own.or_else(|| names.get(&(!is_type, name))).copied()
    }

    pub(super) fn captured(&self, function: Node<'_>) -> Vec<BindingId> {
        let own = self.captured.get(&function.id());
        let mut own: Vec<_> = own.into_iter().flatten().copied().collect();
        own.sort_unstable();
        own
    }

    /// What a function changes within a part of the text, each once. A variable that only this part
    /// sees is left out.
    pub(super) fn changed_in(&self, function: usize, range: &Range<usize>) -> Vec<Change> {
        let changes = self.changes.get(&function);
        let changes = changes.map(Vec::as_slice).unwrap_or_default();
        let first = changes.partition_point(|(at, _)| *at < range.start);
        let mut seen = HashSet::new();
        changes
            .iter()
            .skip(first)
            .take_while(|(at, _)| *at < range.end)
            .map(|(_, change)| *change)
            .filter(|change| seen.insert(*change))
            .filter(|change| match change {
                Change::One(id) => self
                    .binding(*id)
                    .is_some_and(|own| own.seen.start < range.start || own.seen.end > range.end),
                Change::All => true,
            })
            .collect()
    }

    /// Whether a search in the file for a name finds one thing alone.
    pub(super) fn is_only(&self, name: &str) -> bool {
        self.namesakes.get(name).is_none_or(|count| *count < 2)
    }
}

impl<'t> Binding<'t> {
    /// What a constant is given that makes it a declaration of another kind.
    pub(super) fn holds(&self, source: &Source<'t>) -> Option<Holds> {
        if self.is_changed || !matches!(self.kind, Kind::Variable) {
            return None;
        }
        holds(inner(self.value?, source))
    }
}

impl<'t> Learning<'t, '_> {
    fn finish(mut self) -> Outline<'t> {
        let first = self.outline.spaces.first();
        let own = first.into_iter().flat_map(|space| &space.names);
        let passed: Vec<_> = own
            .filter(|((_, name), _)| self.passed.contains(name))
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
        self.settle();
        self.outline
    }

    /// Holds what is done to names against the blocks that they are seen from.
    fn settle(&mut self) {
        let mut seen: HashMap<&'t str, Vec<BindingId>> = HashMap::new();
        let mut entered: Vec<usize> = Vec::new();
        let mut functions: Vec<usize> = Vec::new();
        // Those that can run at any time, each with how many functions there are up to it.
        let mut early: Vec<(usize, usize)> = Vec::new();
        let outline = &mut self.outline;
        for event in take(&mut self.events) {
            match event {
                Event::Enter(number) => {
                    let Some((node, function)) = self.entered.get(number).copied() else {
                        continue;
                    };
                    entered.push(number);
                    if let Some(is_early) = function {
                        functions.push(node);
                        if is_early {
                            early.push((functions.len(), node));
                        }
                    }
                    for id in outline.blocks.get(&node).into_iter().flatten() {
                        if let Some(own) = outline.bindings.get(*id).filter(|own| own.is_value()) {
                            seen.entry(own.name).or_default().push(*id);
                        }
                    }
                }
                Event::Leave => {
                    let left = entered.pop().and_then(|number| self.entered.get(number));
                    let Some((node, function)) = left else {
                        continue;
                    };
                    if function.is_some() {
                        early.pop_if(|(depth, _)| *depth == functions.len());
                        functions.pop();
                    }
                    for id in outline.blocks.get(node).into_iter().flatten() {
                        if let Some(own) = outline.bindings.get(*id).filter(|own| own.is_value())
                            && let Some(own) = seen.get_mut(own.name)
                        {
                            own.pop();
                        }
                    }
                }
                Event::Given(name, at) | Event::Changed(name, at) => {
                    let id = seen.get(name).and_then(|own| own.last()).copied();
                    let Some((id, own)) =
                        id.and_then(|id| Some((id, outline.bindings.get_mut(id)?)))
                    else {
                        continue;
                    };
                    own.is_changed |= matches!(event, Event::Changed(..));
                    own.is_shared |= own.depth != functions.len();
                    if let Some(function) = functions.last() {
                        let changes = outline.changes.entry(*function).or_default();
                        changes.push((at, Change::One(id)));
                    }
                }
                Event::AllChanged(at) => {
                    if let Some(function) = functions.last() {
                        let changes = outline.changes.entry(*function).or_default();
                        changes.push((at, Change::All));
                    }
                }
                Event::Used(name) => {
                    let id = seen.get(name).and_then(|own| own.last()).copied();
                    let own = id.and_then(|id| outline.bindings.get(id));
                    if let (Some(id), Some(own), Some((depth, node))) = (id, own, early.last())
                        && matches!(own.kind, Kind::Variable)
                        && own.depth < *depth
                    {
                        outline.captured.entry(*node).or_default().insert(id);
                    }
                }
            }
        }
        for changes in outline.changes.values_mut() {
            changes.sort_by_key(|(at, _)| *at);
        }
    }

    fn enter_block(&mut self, node: Node<'t>, space: Option<usize>) {
        let function = (self.open.is_empty() || is_function(node.kind()))
            .then(|| is_declared_function(node.kind()));
        self.events.push(Event::Enter(self.entered.len()));
        self.entered.push((node.id(), function));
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
        self.events.push(Event::Leave);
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
    fn declare(&mut self, name: &'t str, kind: Kind<'t>, node: Node<'t>, is_hoisted: bool) {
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
        };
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
                if let Some(own) = node.named_child(0) {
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
                if let Some(own) = node.named_child(0) {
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
                        self.events.push(given);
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
                    if let Some(own) = passed(left, self.source) {
                        self.learn_passed(own, node.child_by_field_name("right"));
                    }
                }
            }
            "update_expression" => {
                if let Some(own) = node.child_by_field_name("argument") {
                    self.change(own, node.start_byte());
                }
            }
            "call_expression" => {
                let function = node.child_by_field_name("function");
                if function.is_some_and(|own| self.source.text(own) == "eval") {
                    self.events.push(Event::AllChanged(node.start_byte()));
                }
            }
            "identifier" | "shorthand_property_identifier" => {
                self.events.push(Event::Used(self.source.text(node)));
            }
            "ambient_declaration" => self.ambient += 1,
            _ => {}
        }
    }

    /// Notes what a value is given to, however it is taken apart.
    fn change(&mut self, target: Node<'t>, at: usize) {
        let target = inner(target, self.source);
        for own in names_in(target) {
            self.events.push(Event::Changed(self.source.text(own), at));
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
                self.events.push(Event::Given(text, node.start_byte()));
            }
        }
    }

    /// `const x = require('./y')` and `const { x } = require('./y')`.
    fn learn_required(&mut self, node: Node<'t>, name: Node<'t>, module: Node<'t>, hoisted: bool) {
        let module =
            literal(module, self.source).and_then(|text| module_named(self.directory, text.text));
        let import = |what| {
            let module = module.clone();
            Kind::Import(Imported { module, what })
        };
        if name.kind() == "identifier" {
            let is_awaited = node
                .child_by_field_name("value")
                .is_some_and(|value| value.kind() == "await_expression");
            let what = if is_awaited {
                What::Whole
            } else {
                What::Required
            };
            self.declare(self.source.text(name), import(what), node, hoisted);
            return;
        }
        for (key, own) in taken_names(name) {
            let kind = member_name(key, self.source)
                .map_or(Kind::Hidden, |key| import(What::Named(key.text)));
            self.declare(self.source.text(own), kind, node, hoisted);
        }
    }

    fn learn_import(&mut self, node: Node<'t>) {
        let clause = child_of(node, &["import_clause", "import_require_clause"]);
        let Some(clause) = clause else { return };
        let text = [node, clause]
            .iter()
            .find_map(|own| own.child_by_field_name("source"));
        let module = text
            .and_then(|text| literal(text, self.source))
            .and_then(|text| module_named(self.directory, text.text));
        for (_, own, what) in imported(clause, self.source) {
            let module = module.clone();
            let kind = Kind::Import(Imported { module, what });
            self.declare(self.source.text(own), kind, node, false);
        }
    }

    fn learn_export(&mut self, node: Node<'t>) {
        if node.child_by_field_name("source").is_some() {
            return;
        }
        if let Some(clause) = child_of(node, &["export_clause"]) {
            for own in named_children(clause) {
                let name = own.child_by_field_name("name");
                let alias = own.child_by_field_name("alias");
                if let (Some(name), None) = (name, alias) {
                    self.passed.insert(self.source.text(name));
                }
            }
        } else if !has_token(node, "default")
            && let Some(block) = self.open.last_mut()
        {
            block.exports = true;
        }
    }

    /// Notes the names that `module.exports` or `exports` passes on as they are.
    fn learn_passed(&mut self, own: Passed<'t>, value: Option<Node<'t>>) {
        let Some(value) = value.map(|value| inner(value, self.source)) else {
            return;
        };
        match own {
            Passed::One(name) => {
                if value.kind() == "identifier" && self.source.text(value) == self.source.text(name)
                {
                    self.passed.insert(self.source.text(name));
                }
            }
            Passed::All => {
                if value.kind() != "object" {
                    return;
                }
                for own in named_children(value) {
                    let (name, value) = match own.kind() {
                        "shorthand_property_identifier" => (own, own),
                        "pair" => {
                            let key = own.child_by_field_name("key").unwrap_or(own);
                            (key, own.child_by_field_name("value").unwrap_or(own))
                        }
                        _ => continue,
                    };
                    let is_name = value.kind() == "identifier" || value == own;
                    if is_name && self.source.text(name) == self.source.text(value) {
                        self.passed.insert(self.source.text(name));
                    }
                }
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

/// The names of an import, each as the module calls it and as the file does, with what it takes in.
pub(super) fn imported<'t>(
    clause: Node<'t>,
    source: &Source<'t>,
) -> Vec<(Node<'t>, Node<'t>, What<'t>)> {
    let mut found = Vec::new();
    for child in named_children(clause) {
        match child.kind() {
            "identifier" if clause.kind() == "import_require_clause" => {
                found.push((child, child, What::Required));
            }
            "identifier" => found.push((child, child, What::Named("default"))),
            "namespace_import" => {
                found.extend(child.named_child(0).map(|own| (own, own, What::Whole)));
            }
            "named_imports" => found.extend(named_children(child).into_iter().filter_map(|own| {
                let name = own.child_by_field_name("name")?;
                let alias = own.child_by_field_name("alias").unwrap_or(name);
                Some((name, alias, What::Named(plain(name, source))))
            })),
            _ => {}
        }
    }
    found
}

/// The names that a pattern takes out of a module, each with its key.
pub(super) fn taken_names(pattern: Node<'_>) -> Vec<(Node<'_>, Node<'_>)> {
    let mut found = Vec::new();
    for child in named_children(pattern) {
        let (key, target) = match child.kind() {
            "pair_pattern" => (
                child.child_by_field_name("key"),
                child.child_by_field_name("value"),
            ),
            "object_assignment_pattern" => {
                let left = child.child_by_field_name("left");
                (left, left)
            }
            _ => (Some(child), Some(child)),
        };
        if let (Some(key), Some(target)) = (key, target) {
            for own in names_in(target) {
                // What is taken out of a part of the module has no name there.
                let is_direct = own == target || target.child_by_field_name("left") == Some(own);
                found.push((if is_direct { key } else { target }, own));
            }
        }
    }
    found
}

impl<'t> Outline<'t> {
    /// A namespace inside another one.
    pub(super) fn space_of_name(&self, above: usize, name: &str) -> Option<usize> {
        self.inner.get(&(above, name)).copied()
    }
}

impl Binding<'_> {
    /// Whether it stands for what declares it, and no code gives it something else.
    pub(super) const fn is_lasting(&self) -> bool {
        matches!(self.kind, Kind::Variable) || !self.is_changed
    }

    pub(super) const fn is_value(&self) -> bool {
        match self.kind {
            Kind::Variable
            | Kind::Function
            | Kind::Class
            | Kind::Enum
            | Kind::Namespace(_)
            | Kind::Import(_)
            | Kind::Hidden => true,
            Kind::Interface | Kind::Alias | Kind::Parameter(_) | Kind::Said => false,
        }
    }

    pub(super) const fn is_type(&self) -> bool {
        match self.kind {
            Kind::Class
            | Kind::Interface
            | Kind::Alias
            | Kind::Enum
            | Kind::Namespace(_)
            | Kind::Import(_)
            | Kind::Parameter(_)
            | Kind::Said
            | Kind::Hidden => true,
            Kind::Variable | Kind::Function => false,
        }
    }
}
