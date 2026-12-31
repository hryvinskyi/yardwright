//! The second reading: the facts, as the text is gone through in the order in which it stands.

mod annotations;
mod binds;
mod broken;
mod calls;
mod changes;
mod checks;
mod classes;
mod flow;
mod imports;
mod items;
mod members;
mod names;
mod patterns;
mod quoted;
mod values;
mod variables;

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;
use yw_code_model::facts::{LocalId, ModuleRef, NamePath};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::reader::Budget;
use yw_code_model::terms::Term;

use super::outline::{Kind, Outline};
use super::portions::Marks;
use super::standing::Standing;
use super::written::File;
use crate::parts::gathering::Gathering;
use crate::parts::scopes::Scopes;
use crate::parts::source::Source;
use crate::parts::trees::TreeParser;
use crate::parts::walk::{Open, Visitor, Walked, Way, walk};
use classes::ClassFrame;
use flow::Closer;
use items::{Frame, TypeParameter};
use values::Value;

/// How many walks may lie inside each other, where a part of the text is read before the text in
/// front of it.
const DEEPEST_WALKS: usize = 16;

/// What the reading tells of one declaration besides its facts.
#[derive(Debug, Default)]
pub(super) struct Declared {
    /// The nodes whose digests are its own.
    pub(super) nodes: Vec<usize>,
    /// Types that its users depend on and that its own text does not state.
    pub(super) more: Vec<Term>,
}

/// What the reading tells besides the facts.
#[derive(Debug, Default)]
pub(super) struct Told {
    /// One for each declaration, by its id.
    pub(super) declarations: Vec<Declared>,
    pub(super) marks: Marks,
}

pub(super) struct Reader<'t, 'a> {
    source: &'a Source<'t>,
    outline: &'a Outline<'t>,
    file: &'a File,
    parser: &'a mut TreeParser,
    budget: &'a dyn Budget,
    facts: Gathering,
    told: Told,
    scopes: Scopes,
    /// What of the module around the present node runs only sometimes.
    standing: Standing,
    /// The nodes of the blocks that the walk is inside of, the module first.
    blocks: Vec<usize>,
    frames: Vec<Frame<'t>>,
    classes: Vec<ClassFrame<'t>>,
    /// The declarations that the walk is inside of, the innermost last.
    sources: Vec<LocalId>,
    /// What is done when the walk leaves a node.
    closers: Vec<(usize, Closer<'t>)>,
    /// The nodes that are given a value and not read.
    targets: HashSet<usize>,
    /// What the objects of the attributes that are given values are.
    owners: HashMap<usize, Value>,
    /// Where the module gives something else to a name that it takes in, each with where the value
    /// leads when that is told.
    instead: HashMap<usize, Option<NamePath>>,
    /// The variables of the module that were declared.
    variables: HashMap<&'t str, LocalId>,
    /// The type parameters that can be seen, with their bounds.
    generics: Vec<TypeParameter>,
    /// The attributes of modules and classes that other files declare, and that this one changes,
    /// each with the module and the name of its owner.
    patched: HashSet<(ModuleRef, String, String)>,
    /// The members of the classes of this file that are given another value, by the class and the
    /// name, each with whether that is written through the class and not through an object.
    doubts: HashMap<(String, String), bool>,
    /// The declarations that are properties.
    properties: HashSet<LocalId>,
    /// The types of the signatures that stand for an implementation, by block and name.
    overloads: HashMap<(usize, &'t str), Vec<Term>>,
    /// The first signature of a name that no implementation follows.
    overload_heads: HashMap<(usize, &'t str), LocalId>,
    /// The parameters that an annotation states the type of, by block and name.
    annotated: HashSet<(usize, &'t str)>,
    /// The definition with its decorators that the walk has just gone into.
    above_definition: Option<Node<'t>>,
    /// The statements whose value is read as a type.
    aliases: HashSet<usize>,
    /// The parts that were read before the walk came to them.
    read_ahead: HashSet<usize>,
    /// Where the present statement starts, when it is an expression or an assignment.
    statement: usize,
    /// How many loops are around the present node.
    loops: usize,
    /// Whether the `with` that the walk is in waits for what it enters.
    is_async_with: bool,
    /// Whether something before the present definition may put another one in its place.
    is_wrapped: bool,
    /// What the last walk of a part gave.
    last: Option<Value>,
    walks: usize,
}

impl<'t, 'a> Reader<'t, 'a> {
    pub(super) fn new(
        source: &'a Source<'t>,
        outline: &'a Outline<'t>,
        file: &'a File,
        parser: &'a mut TreeParser,
        budget: &'a dyn Budget,
    ) -> Self {
        Self {
            source,
            outline,
            file,
            parser,
            budget,
            facts: Gathering::new(),
            told: Told::default(),
            scopes: Scopes::new(),
            standing: Standing::default(),
            blocks: Vec::new(),
            frames: Vec::new(),
            classes: Vec::new(),
            sources: Vec::new(),
            closers: Vec::new(),
            targets: HashSet::new(),
            owners: HashMap::new(),
            instead: HashMap::new(),
            variables: HashMap::new(),
            generics: Vec::new(),
            patched: HashSet::new(),
            doubts: HashMap::new(),
            properties: HashSet::new(),
            overloads: HashMap::new(),
            overload_heads: HashMap::new(),
            annotated: HashSet::new(),
            above_definition: None,
            aliases: HashSet::new(),
            read_ahead: HashSet::new(),
            statement: 0,
            loops: 0,
            is_async_with: false,
            is_wrapped: false,
            last: None,
            walks: 0,
        }
    }

    /// The facts of a module; none when the budget ended first.
    pub(super) fn read(mut self, root: Node<'t>) -> Option<(Gathering, Told)> {
        self.blocks.push(root.id());
        self.tell_broken(root);
        self.find_patches();
        self.find_instead();
        let budget = self.budget;
        if walk(root, &mut self, budget) == Walked::Stopped {
            return None;
        }
        self.settle_doubts();
        self.tell_instead();
        Some((self.facts, self.told))
    }

    /// Walks a part of the text by itself and tells what it gives.
    fn evaluate(&mut self, node: Node<'t>) -> Value {
        let at = self.source.span(node);
        if self.walks >= DEEPEST_WALKS {
            self.gap(GapReason::TermTooLarge, at);
            return Value::unknown(at);
        }
        self.walks += 1;
        self.last = None;
        let budget = self.budget;
        walk(node, self, budget);
        self.walks -= 1;
        self.last.take().unwrap_or_else(|| Value::unknown(at))
    }

    fn gap(&mut self, reason: GapReason, at: Span) {
        if let Some(site) = self.source.site(at) {
            self.facts.gap(reason, site, None);
        }
    }

    /// The declaration that holds the references of this place.
    fn holder(&self) -> Option<LocalId> {
        self.sources.last().copied()
    }

    /// The kind of the block that the walk is in.
    fn block_kind(&self) -> Kind {
        let block = self.blocks.last();
        let block = block.and_then(|block| self.outline.block(*block));
        block.map_or(Kind::Module, |block| block.kind)
    }

    /// Whether a node is passed because something else reads it, or because it says nothing.
    fn is_passed(&mut self, node: Node<'t>, field: Option<&str>, above: Option<Node<'t>>) -> bool {
        let around = above.map_or("", |above| above.kind());
        // What could not be parsed is not read as code.
        if node.is_error() || node.is_missing() || self.read_ahead.contains(&node.id()) {
            return true;
        }
        match (around, field) {
            ("function_definition" | "class_definition", Some("name" | "return_type"))
            | ("keyword_argument", Some("name"))
            | ("attribute", Some("attribute"))
            | ("for_in_clause", Some("right"))
            | ("assignment", Some("type"))
            | ("named_expression", Some("name")) => true,
            ("assignment", Some("right")) => {
                above.is_some_and(|above| self.aliases.contains(&above.id()))
            }
            _ => matches!(
                node.kind(),
                "comment"
                    | "type"
                    | "type_parameter"
                    | "future_import_statement"
                    | "global_statement"
                    | "nonlocal_statement"
            ),
        }
    }
}

impl<'t> Visitor<'t> for Reader<'t, '_> {
    type Gives = Value;

    fn enter(
        &mut self,
        node: Node<'t>,
        field: Option<&'t str>,
        above: Option<&Open<'t, Value>>,
    ) -> Way<'t> {
        if let Some(above) = above {
            self.arrive(node, field, above);
        }
        let above = above.map(|above| above.node);
        let way = self.meet(node, field, above);
        // A node that is passed is not left, so what waits for that is done here.
        if matches!(way, Way::Past) {
            self.close(node);
        } else if self.block_kind() == Kind::Module {
            self.standing.enter(node, above, self.source);
        }
        way
    }

    fn leave(&mut self, left: Open<'t, Value>, above: Option<&Open<'t, Value>>) -> Option<Value> {
        let node = left.node;
        let value = self.gives(left, above);
        self.close(node);
        self.standing.leave(node);
        if above.is_none() {
            self.last = value;
            return None;
        }
        value
    }
}

impl<'t> Reader<'t, '_> {
    /// Takes what a node says before its children are read.
    fn meet(&mut self, node: Node<'t>, field: Option<&str>, above: Option<Node<'t>>) -> Way<'t> {
        // A word of the language has the kind of what it starts, and says nothing by itself.
        let is_word = !node.is_named() && !node.is_missing();
        if is_word || self.is_passed(node, field, above) {
            return Way::Past;
        }
        match node.kind() {
            "import_statement" | "import_from_statement" => {
                self.import(node);
                return Way::Past;
            }
            "type_alias_statement" => {
                self.type_alias(node);
                return Way::Past;
            }
            "function_definition" => self.enter_function(node, above),
            "class_definition" => {
                self.above_definition =
                    above.filter(|above| above.kind() == "decorated_definition");
                self.enter_class(node);
            }
            "parameters" | "lambda_parameters" => return Way::Past,
            "argument_list" if field == Some("superclasses") => return Way::Past,
            "case_pattern" => {
                self.pattern(node);
                return Way::Past;
            }
            "decorator" => {
                if !self.meet_decorator(node) {
                    return Way::Past;
                }
            }
            "expression_statement" => self.statement = node.start_byte(),
            "assignment" => self.enter_assignment(node),
            "delete_statement" => self.mark_removed(node),
            "augmented_assignment" => {
                if let Some(left) = node.child_by_field_name("left") {
                    self.computed_list(node, left);
                }
            }
            "for_statement" => self.mark(node.child_by_field_name("left")),
            "as_pattern_target" => self.mark(Some(node)),
            "with_clause" => {
                self.is_async_with = above
                    .and_then(|above| above.child(0))
                    .is_some_and(|first| first.kind() == "async");
            }
            "lambda" => self.enter_lambda(node),
            "list_comprehension"
            | "set_comprehension"
            | "dictionary_comprehension"
            | "generator_expression" => self.enter_comprehension(node),
            _ => {}
        }
        Way::Into
    }
}
