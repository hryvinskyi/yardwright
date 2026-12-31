//! The types that annotations state.

use tree_sitter::Node;
use yw_code_model::facts::{
    DeclarationKind, ModuleRef, NameGround, NamePath, ReferenceRole, Target,
};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::{DEEPEST_TERM, MOST_TERM_NODES, Origin, Term, TermKind};

use super::super::terms;
use super::super::written::{dotted, literal, only, parts, single, standard};
use super::Reader;
use super::names::{Meaning, nowhere};
use crate::parts::paths::NamePathBuilder;

/// The modules of the library whose names stand for types of the language.
const TYPE_LIBRARIES: [&str; 3] = ["typing", "collections", "collections.abc"];

/// The names of types that hold values, each with what such a type is called here.
const HOLDING: [(&str, &str); 20] = [
    ("list", "list"),
    ("List", "list"),
    ("dict", "dict"),
    ("Dict", "dict"),
    ("Mapping", "dict"),
    ("MutableMapping", "dict"),
    ("defaultdict", "dict"),
    ("set", "set"),
    ("Set", "set"),
    ("frozenset", "set"),
    ("FrozenSet", "set"),
    ("Iterable", "Iterable"),
    ("Iterator", "Iterator"),
    ("AsyncIterable", "AsyncIterable"),
    ("AsyncIterator", "AsyncIterator"),
    ("Generator", "Generator"),
    ("AsyncGenerator", "AsyncGenerator"),
    ("Sequence", "Sequence"),
    ("MutableSequence", "MutableSequence"),
    ("Collection", "Collection"),
];

/// Which names of an annotation are told as uses while its type is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Telling {
    All,
    /// Those that stand in a string, where the walk reads none.
    InStrings,
    None,
}

/// How an annotation is read.
#[derive(Debug, Clone, Copy)]
pub(super) struct Depth {
    levels: usize,
    telling: Telling,
}

impl Depth {
    pub(super) const TOLD: Self = Self {
        levels: 0,
        telling: Telling::All,
    };
    /// For a type that is written as a value, whose names the walk reads itself.
    const AS_VALUE: Self = Self {
        levels: 0,
        telling: Telling::InStrings,
    };
    /// For what is told elsewhere.
    const UNTOLD: Self = Self {
        levels: 0,
        telling: Telling::None,
    };

    const fn deeper(self) -> Self {
        Self {
            levels: self.levels + 1,
            ..self
        }
    }

    const fn in_a_string(self) -> Self {
        let telling = match self.telling {
            Telling::All | Telling::InStrings => Telling::All,
            Telling::None => Telling::None,
        };
        Self { telling, ..self }
    }

    fn is_told(self) -> bool {
        self.telling == Telling::All
    }
}

/// What of an annotation is no type and is left to be read as expressions.
type Values<'n> = Vec<Node<'n>>;

impl<'t> Reader<'t, '_> {
    /// The type that an annotation states. Whatever else is written in it is read as well.
    pub(super) fn annotation(&mut self, node: Node<'t>, depth: Depth) -> Term {
        let mut values = Values::new();
        let (term, _) = self.starred_or_not(node, depth, &mut values);
        for value in values {
            self.evaluate(value);
        }
        term
    }

    /// The type that a value names, as the first argument of `cast` does.
    pub(super) fn type_as_value(&mut self, node: Node<'_>) -> Term {
        self.starred_or_not(node, Depth::AS_VALUE, &mut Values::new())
            .0
    }

    fn type_of<'n>(&mut self, node: Node<'n>, depth: Depth, values: &mut Values<'n>) -> Term {
        self.starred_or_not(node, depth, values).0
    }

    /// The type that an annotation states, and whether a star or its other spelling, `Unpack`, puts
    /// any number of values there, of which it is the type of each.
    fn starred_or_not<'n>(
        &mut self,
        node: Node<'n>,
        depth: Depth,
        values: &mut Values<'n>,
    ) -> (Term, bool) {
        let at = self.source.span(node);
        if depth.levels >= DEEPEST_TERM {
            if depth.is_told() {
                self.unread(GapReason::TermTooLarge, node);
            }
            return (Term::unknown(GapReason::TermTooLarge, Some(at)), false);
        }
        let deeper = depth.deeper();
        let starred = match node.kind() {
            "type" | "parenthesized_expression" => {
                return match only(node) {
                    Some(inner) => self.starred_or_not(inner, deeper, values),
                    None => (terms::unknown(at), false),
                };
            }
            "string" => return self.quoted(node, deeper),
            "list_splat" | "list_splat_pattern" | "splat_type" => only(node),
            "generic_type" | "subscript" => self.unpacked(node),
            _ => None,
        };
        if let Some(starred) = starred {
            let all = self.type_of(starred, deeper, values);
            return (terms::element(&all, at), true);
        }
        let own = self.one_type(node, depth, values);
        // The grammar gives a star to the first name behind it, and it stands before the whole type.
        if self.source.text(node).starts_with('*') {
            return (terms::element(&own, at), true);
        }
        (own, false)
    }

    /// Leaves a gap for a part whose names are not told, and keeps them for a search.
    pub(super) fn unread(&mut self, reason: GapReason, node: Node<'_>) {
        self.gap(reason, self.source.span(node));
        self.keep_words(self.source.text(node));
    }

    /// What stands between the brackets of `Unpack[...]`.
    fn unpacked<'n>(&self, node: Node<'n>) -> Option<Node<'n>> {
        let (base, arguments) = generic(node)?;
        let (module, name) = self.library(base)?;
        let is_star = TYPE_LIBRARIES.contains(&standard(&module)) && name == "Unpack";
        arguments.into_iter().next().filter(|_| is_star)
    }

    /// The type that something other than a star states.
    fn one_type<'n>(&mut self, node: Node<'n>, depth: Depth, values: &mut Values<'n>) -> Term {
        let at = self.source.span(node);
        let deeper = depth.deeper();
        match node.kind() {
            "none" => terms::null(at),
            "identifier" | "attribute" | "member_type" => self.type_name(node, &[], depth, values),
            "generic_type" | "subscript" => match generic(node) {
                Some((base, arguments)) => self.type_name(base, &arguments, depth, values),
                None => terms::unknown(at),
            },
            "binary_operator" | "union_type" if is_choice(node) => {
                self.alternatives(node, deeper, values)
            }
            "ellipsis" => terms::any_number(at),
            // The types of parameters, which stand for no type by themselves.
            "list" | "tuple" | "expression_list" | "slice" | "constrained_type" => {
                self.all_types(&parts(node), depth, values);
                terms::unknown(at)
            }
            "concatenated_string" => {
                if depth.in_a_string().is_told() {
                    self.unread(GapReason::GrammarError, node);
                }
                terms::unknown(at)
            }
            _ => {
                self.leave_values(node, depth, values);
                terms::unknown(at)
            }
        }
    }

    /// Leaves an expression to be read as one. In the place of a type the grammar takes some
    /// expressions for types, whose parts are left each by itself then.
    fn leave_values<'n>(&mut self, node: Node<'n>, depth: Depth, values: &mut Values<'n>) {
        if !depth.is_told() {
            return;
        }
        let mut waiting = vec![node];
        while let Some(node) = waiting.pop() {
            match node.kind() {
                "type" | "generic_type" | "type_parameter" | "union_type" | "constrained_type"
                | "splat_type" => waiting.extend(parts(node).into_iter().rev()),
                "member_type" => {
                    let mut inner = parts(node);
                    if let Some(member) = inner.pop() {
                        let at = self.source.span(member);
                        let name = self.source.text(member);
                        let target = Target::Member {
                            receiver: terms::unknown(at),
                            name: name.to_owned(),
                        };
                        self.refer(ReferenceRole::Value, name, target, at);
                    }
                    waiting.extend(inner);
                }
                _ => values.push(node),
            }
        }
    }

    /// The types on the two sides of each `|`.
    fn alternatives<'n>(&mut self, node: Node<'n>, depth: Depth, values: &mut Values<'n>) -> Term {
        let at = self.source.span(node);
        let mut waiting = vec![node];
        let mut variants = Vec::new();
        while let Some(node) = waiting.pop() {
            if is_choice(node) {
                waiting.extend(parts(node).into_iter().rev());
            } else if node.kind() == "type" {
                waiting.extend(only(node));
            } else {
                let variant = self.type_of(node, depth, values);
                if variants.len() <= MOST_TERM_NODES {
                    variants.push(variant);
                }
            }
        }
        terms::union(variants, at).unwrap_or_else(|| terms::unknown(at))
    }

    /// The type that stands in a string, and whether a star stands before it there. One that cannot
    /// be read leaves a gap.
    fn quoted(&mut self, node: Node<'_>, depth: Depth) -> (Term, bool) {
        let depth = depth.in_a_string();
        let content = literal(node, self.source);
        let tree = content.and_then(|(_, content)| {
            self.parser
                .parse_part(self.source.all(), content, self.budget)
        });
        let root = tree.as_ref().map(|tree| tree.root_node());
        let root = root.filter(|root| !root.has_error());
        if let Some(written) = root.and_then(single).and_then(single) {
            let mut values = Values::new();
            let told = self.starred_or_not(written, depth, &mut values);
            for value in values {
                self.value_in_a_string(value);
            }
            return told;
        }
        if depth.is_told() {
            self.unread(GapReason::GrammarError, node);
        }
        (terms::unknown(self.source.span(node)), false)
    }

    /// The type of a name, with the types between its brackets.
    fn type_name<'n>(
        &mut self,
        node: Node<'n>,
        arguments: &[Node<'n>],
        depth: Depth,
        values: &mut Values<'n>,
    ) -> Term {
        let at = self.source.span(node);
        let name = self.source.text(node);
        if node.kind() == "identifier"
            && let Some(own) = self.generics.iter().rev().find(|own| own.name == name)
        {
            let (bounds, is_variable) = (own.bounds.clone(), own.is_variable);
            if is_variable {
                self.tell_type(node, depth, values);
            }
            self.all_types(arguments, depth, values);
            let name = name.to_owned();
            return terms::stated(TermKind::Parameter { name, bounds }, at);
        }
        let library = self.library(node);
        let library = library.filter(|(module, _)| TYPE_LIBRARIES.contains(&standard(module)));
        if let Some((_, own)) = library {
            return self.special(own, arguments, at, depth, values);
        }
        if node.kind() == "identifier"
            && matches!(
                self.meaning_as_type(name, node.start_byte()),
                Meaning::Builtin
            )
        {
            return match name {
                "int" | "str" | "float" | "bool" | "bytes" => terms::builtin(name, at),
                "object" => terms::unknown(at),
                _ => self.special(name, arguments, at, depth, values),
            };
        }
        if let Some(bound) = self.outline.type_variables.get(name).copied()
            && node.kind() == "identifier"
        {
            let bounds = self.bounds(bound);
            self.tell_type(node, depth, values);
            self.all_types(arguments, depth, values);
            let name = name.to_owned();
            return terms::stated(TermKind::Parameter { name, bounds }, at);
        }
        let path = self.tell_type(node, depth, values);
        let arguments = self.all_types(arguments, depth, values);
        terms::named(path, arguments, at)
    }

    /// Where the name of a type leads, which is told as a use of it. A member of what is no module is
    /// one that only an expression reads.
    fn tell_type<'n>(&mut self, node: Node<'n>, depth: Depth, values: &mut Values<'n>) -> NamePath {
        let (path, last) = self.type_path(node);
        if let Some((written, span)) = last.filter(|_| depth.is_told()) {
            let role = if node.kind() == "identifier" && self.is_held_by_a_variable(written) {
                ReferenceRole::Value
            } else {
                ReferenceRole::Type
            };
            self.refer(role, written, Target::Path(path.clone()), span);
            self.tell_owners(node);
        } else {
            self.leave_values(node, depth, values);
        }
        path
    }

    /// Whether a name of a type is that of a variable of the module, such as a type variable, which is
    /// declared as no type.
    fn is_held_by_a_variable(&mut self, name: &str) -> bool {
        let is_of_module = self.binding(name).is_none_or(|(block, _)| block == 0);
        let known = self.variables.get(name).copied();
        let declared = known.and_then(|id| self.facts.declaration(id));
        is_of_module && declared.is_some_and(|own| own.kind == DeclarationKind::Constant)
    }

    /// Tells the classes that a type is taken of: `Outer` in `Outer.Inner`. The names that the text
    /// says are modules are no uses of anything.
    pub(super) fn tell_owners(&mut self, node: Node<'_>) {
        let chain = chain_of(node);
        let chain = chain.filter(|(root, chain)| root.kind() == "identifier" && !chain.is_empty());
        let Some((root, chain)) = chain else {
            return;
        };
        let name = self.source.text(root);
        let Meaning::Path { path, module } = self.meaning_as_type(name, root.start_byte()) else {
            return;
        };
        let mut inside = module_inside(&path, module.clone());
        if module.is_none() {
            let at = self.source.span(root);
            self.refer(ReferenceRole::Value, name, Target::Path(path), at);
        }
        for between in chain.iter().skip(1).rev() {
            let name = self.source.text(*between);
            let own = inside.as_ref().and_then(|module| joined(module, name));
            if !own.as_ref().is_some_and(|own| self.is_submodule(own)) {
                let written = NamePathBuilder::new(name);
                let path = match inside {
                    Some(module) => written.candidate(NameGround::Import, 0, module, name, &[]),
                    None => written,
                };
                let at = self.source.span(*between);
                let target = Target::Path(path.build());
                self.refer(ReferenceRole::Value, name, target, at);
            }
            inside = own;
        }
    }

    /// The type of an instance of the class that a value names. A name that the file gives another
    /// value may hold another class by then.
    pub(super) fn instance_of(&mut self, class: Node<'t>) -> Term {
        if class.kind() == "identifier" && self.is_given_anew(self.source.text(class)) {
            return terms::unknown(self.source.span(class));
        }
        self.annotation(class, Depth::UNTOLD)
    }

    /// The types that stand beside each other, of which a term has room for so many.
    fn all_types<'n>(
        &mut self,
        nodes: &[Node<'n>],
        depth: Depth,
        values: &mut Values<'n>,
    ) -> Vec<Term> {
        let all = nodes.iter();
        let all = all.map(|node| self.type_of(*node, depth.deeper(), values));
        let mut all: Vec<Term> = all.collect();
        all.truncate(MOST_TERM_NODES);
        all
    }

    /// The bound of a type variable. Only its name is taken: it may name the variable itself.
    pub(super) fn bounds(&mut self, bound: Option<Node<'_>>) -> Vec<NamePath> {
        bound
            .map(|bound| {
                let bound = only(bound)
                    .filter(|_| bound.kind() == "type")
                    .unwrap_or(bound);
                self.type_path(bound).0
            })
            .filter(|path| !path.candidates.is_empty())
            .into_iter()
            .collect()
    }

    /// A type of the language or of its library. Whatever stands between its brackets is read, also
    /// where the type itself is not known.
    fn special<'n>(
        &mut self,
        name: &str,
        arguments: &[Node<'n>],
        at: Span,
        depth: Depth,
        values: &mut Values<'n>,
    ) -> Term {
        let unknown = || terms::unknown(at);
        match name {
            "Literal" => {
                self.literals(arguments, depth, values);
                return unknown();
            }
            "Annotated" => {
                let (first, rest) = arguments.split_at(arguments.len().min(1));
                let first = self.all_types(first, depth, values);
                for value in rest {
                    self.leave_values(*value, depth, values);
                }
                return first.into_iter().next().unwrap_or_else(unknown);
            }
            "tuple" | "Tuple" => {
                let deeper = depth.deeper();
                let places = arguments.iter();
                let places = places.map(|one| self.starred_or_not(*one, deeper, values));
                let mut places: Vec<(Term, bool)> = places.collect();
                places.truncate(MOST_TERM_NODES);
                return terms::tuple_of(places, at);
            }
            _ => {}
        }
        let arguments = self.all_types(arguments, depth, values);
        if let Some((_, kind)) = HOLDING.iter().find(|(written, _)| *written == name) {
            return terms::nameless(kind, arguments, at);
        }
        let mut arguments = arguments.into_iter();
        match name {
            "Optional" => {
                let Some(term) = arguments.next() else {
                    return unknown();
                };
                terms::union([term, terms::null(at)], at).unwrap_or_else(unknown)
            }
            "Union" => terms::union(arguments, at).unwrap_or_else(unknown),
            "ClassVar" | "Final" | "Required" | "NotRequired" | "ReadOnly" => {
                arguments.next().unwrap_or_else(unknown)
            }
            "Type" | "type" => arguments.next().map_or_else(unknown, terms::class),
            // The types of the parameters are not a part of what a function gives.
            "Callable" => {
                let result = arguments.nth(1).unwrap_or_else(unknown);
                terms::function(result, at, Origin::Declared)
            }
            "Awaitable" | "Coroutine" => arguments
                .last()
                .map_or_else(unknown, |result| terms::coroutine(result, at)),
            "Self" => terms::stated(TermKind::This, at),
            "LiteralString" => terms::builtin("str", at),
            _ => unknown(),
        }
    }

    /// What stands between the brackets of `Literal[...]`: values, of which a text names nothing, and
    /// other types of this kind.
    fn literals<'n>(&mut self, written: &[Node<'n>], depth: Depth, values: &mut Values<'n>) {
        for one in written {
            let inner = only_of_type(*one);
            match inner.kind() {
                "generic_type" | "subscript" => {
                    self.type_of(inner, depth.deeper(), values);
                }
                "string" | "concatenated_string" => {}
                _ => self.leave_values(inner, depth, values),
            }
        }
    }

    /// Where the name of a type leads, with its last part as it stands in the text.
    pub(super) fn type_path<'n>(&mut self, node: Node<'n>) -> (NamePath, Option<(&'t str, Span)>) {
        let written = self.source.text(node);
        let Some((inner, mut chain)) = chain_of(node) else {
            return (nowhere(written), None);
        };
        if inner.kind() == "member_type" {
            chain = dotted(inner, self.source)
                .into_iter()
                .map(|(_, node)| node)
                .collect();
        }
        if inner.kind() != "identifier" {
            self.keep_last(&chain);
            return (nowhere(written), None);
        }
        let name = self.source.text(inner);
        let meaning = self.meaning_as_type(name, inner.start_byte());
        let Some(last) = chain.first().copied() else {
            let path = match meaning {
                Meaning::Path { path, .. } | Meaning::Several(path) => path,
                Meaning::Variable(_) | Meaning::Member | Meaning::Builtin => nowhere(name),
            };
            return (path, Some((name, self.source.span(inner))));
        };
        let Meaning::Path { path, module } = meaning else {
            self.keep_last(&chain);
            return (nowhere(written), None);
        };
        let module = self.module_of(&path, module, &chain);
        let own = self.source.text(last);
        let path = module.map_or_else(
            || nowhere(written),
            |module| {
                NamePathBuilder::new(written)
                    .candidate(NameGround::Import, 0, module, own, &[])
                    .build()
            },
        );
        (path, Some((own, self.source.span(last))))
    }

    /// Keeps the last name of a chain that leads nowhere, so that a search for it does not claim that
    /// it is not there.
    fn keep_last(&mut self, chain: &[Node<'_>]) {
        if let Some(last) = chain.first() {
            self.facts.word(self.source.text(*last));
        }
    }

    /// The module that holds the last name of a chain, whose names stand from the last to the first.
    fn module_of(
        &self,
        path: &NamePath,
        module: Option<ModuleRef>,
        chain: &[Node<'_>],
    ) -> Option<ModuleRef> {
        let between = chain.iter().skip(1).rev();
        let between = between.map(|node| self.source.text(*node).to_owned());
        let mut module = module_inside(path, module)?;
        for name in between {
            module = joined(&module, &name)?;
        }
        Some(module)
    }
}

/// What an attribute is taken of at last, with the names behind that from the last to the first.
fn chain_of(node: Node<'_>) -> Option<(Node<'_>, Vec<Node<'_>>)> {
    let mut chain = Vec::new();
    let mut inner = node;
    while inner.kind() == "attribute" && chain.len() < DEEPEST_TERM {
        chain.push(inner.child_by_field_name("attribute")?);
        inner = inner.child_by_field_name("object")?;
    }
    Some((inner, chain))
}

/// The module that a name stands for. A name that is imported or declared here, and that a name is
/// taken of, is read as one.
fn module_inside(path: &NamePath, module: Option<ModuleRef>) -> Option<ModuleRef> {
    if module.is_some() {
        return module;
    }
    match path.candidates.as_slice() {
        [first] if matches!(first.ground, NameGround::Import | NameGround::SameFile) => {
            joined(&first.module, &first.name)
        }
        _ => None,
    }
}

/// Whether a node states types beside each other of which a value has one.
fn is_choice(node: Node<'_>) -> bool {
    match node.kind() {
        "union_type" => true,
        "binary_operator" => node
            .child_by_field_name("operator")
            .is_some_and(|operator| operator.kind() == "|"),
        _ => false,
    }
}

/// The module of a name inside a module.
pub(super) fn joined(module: &ModuleRef, name: &str) -> Option<ModuleRef> {
    let with = |segments: &[String]| {
        let mut segments = segments.to_vec();
        segments.push(name.to_owned());
        segments
    };
    match module {
        ModuleRef::Absolute(segments) => Some(ModuleRef::Absolute(with(segments))),
        ModuleRef::Tree(segments) => Some(ModuleRef::Tree(with(segments))),
        ModuleRef::Root(_) | ModuleRef::Named(_) | ModuleRef::Package { .. } => None,
    }
}

/// The name before the brackets of a type, without a star before it, and what stands between them.
fn generic(node: Node<'_>) -> Option<(Node<'_>, Vec<Node<'_>>)> {
    if node.kind() == "generic_type" {
        let mut children = parts(node).into_iter();
        let base = children.next()?;
        return Some((base, children.flat_map(parts).collect()));
    }
    let base = node.child_by_field_name("value")?;
    let base = only(base)
        .filter(|_| base.kind() == "list_splat")
        .unwrap_or(base);
    let mut cursor = node.walk();
    let arguments = node.children_by_field_name("subscript", &mut cursor);
    Some((base, arguments.collect()))
}

/// What a `type` node holds, or the node itself.
fn only_of_type(node: Node<'_>) -> Node<'_> {
    only(node).filter(|_| node.kind() == "type").unwrap_or(node)
}
