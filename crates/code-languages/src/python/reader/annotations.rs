//! The types that annotations state.

use tree_sitter::Node;
use yw_code_model::facts::{ModuleRef, NameGround, NamePath, ReferenceRole, Target};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::{DEEPEST_TERM, MOST_TERM_NODES, Origin, Term, TermKind};

use super::super::terms;
use super::super::written::{dotted, literal, only, parts, standard};
use super::Reader;
use super::names::{Meaning, nowhere};
use crate::parts::paths::NamePathBuilder;

/// The modules of the library whose names stand for types of the language.
const TYPE_LIBRARIES: [&str; 3] = ["typing", "collections", "collections.abc"];

/// The names of types that hold values, each with what such a type is called here.
const HOLDING: [(&str, &str); 22] = [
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
    ("tuple", "tuple"),
    ("Tuple", "tuple"),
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

/// How an annotation is read.
#[derive(Debug, Clone, Copy)]
pub(super) struct Depth {
    levels: usize,
    /// Whether the names in it are references of their own here.
    is_told: bool,
}

impl Depth {
    pub(super) const TOLD: Self = Self {
        levels: 0,
        is_told: true,
    };
    /// For a place where the walk reads the names itself.
    pub(super) const UNTOLD: Self = Self {
        levels: 0,
        is_told: false,
    };

    const fn deeper(self) -> Self {
        Self {
            levels: self.levels + 1,
            ..self
        }
    }
}

impl<'t> Reader<'t, '_> {
    /// The type that an annotation states.
    pub(super) fn annotation(&mut self, node: Node<'_>, depth: Depth) -> Term {
        let at = self.source.span(node);
        if depth.levels >= DEEPEST_TERM {
            return Term::unknown(GapReason::TermTooLarge, Some(at));
        }
        let deeper = depth.deeper();
        match node.kind() {
            "type" | "parenthesized_expression" => match only(node) {
                Some(inner) => self.annotation(inner, deeper),
                None => terms::unknown(at),
            },
            "none" => terms::null(at),
            "identifier" | "attribute" | "member_type" => self.type_name(node, &[], depth),
            "generic_type" => {
                let mut children = parts(node).into_iter();
                let Some(base) = children.next() else {
                    return terms::unknown(at);
                };
                let arguments: Vec<Node<'_>> = children.flat_map(parts).collect();
                self.type_name(base, &arguments, depth)
            }
            "subscript" => {
                let Some(base) = node.child_by_field_name("value") else {
                    return terms::unknown(at);
                };
                let mut cursor = node.walk();
                let arguments: Vec<Node<'_>> = node
                    .children_by_field_name("subscript", &mut cursor)
                    .collect();
                self.type_name(base, &arguments, depth)
            }
            "binary_operator" | "union_type" => self.alternatives(node, deeper),
            "string" => self.quoted(node, deeper),
            "ellipsis" => terms::any_number(at),
            _ => terms::unknown(at),
        }
    }

    /// The types on the two sides of each `|`.
    fn alternatives(&mut self, node: Node<'_>, depth: Depth) -> Term {
        let at = self.source.span(node);
        let mut waiting = vec![node];
        let mut variants = Vec::new();
        while let Some(node) = waiting.pop() {
            let is_choice = match node.kind() {
                "union_type" => true,
                "binary_operator" => node
                    .child_by_field_name("operator")
                    .is_some_and(|operator| operator.kind() == "|"),
                _ => false,
            };
            if is_choice {
                waiting.extend(parts(node).into_iter().rev());
            } else if node.kind() == "type" {
                waiting.extend(only(node));
            } else if variants.len() <= MOST_TERM_NODES {
                variants.push(self.annotation(node, depth));
            }
        }
        terms::union(variants, at).unwrap_or_else(|| terms::unknown(at))
    }

    /// The type that stands in a string.
    fn quoted(&mut self, node: Node<'_>, depth: Depth) -> Term {
        let at = self.source.span(node);
        let Some((_, content)) = literal(node, self.source) else {
            return terms::unknown(at);
        };
        let tree = self
            .parser
            .parse_part(self.source.all(), content, self.budget);
        let Some(tree) = tree else {
            return terms::unknown(at);
        };
        let written = only(tree.root_node()).and_then(only);
        match written {
            Some(written) if !tree.root_node().has_error() => self.annotation(written, depth),
            _ => terms::unknown(at),
        }
    }

    /// The type of a name, with the types between its brackets.
    fn type_name(&mut self, node: Node<'_>, arguments: &[Node<'_>], depth: Depth) -> Term {
        let at = self.source.span(node);
        let name = self.source.text(node);
        if node.kind() == "identifier"
            && let Some((_, bounds)) = self.generics.iter().rev().find(|(own, _)| own == name)
        {
            let bounds = bounds.clone();
            let name = name.to_owned();
            return terms::stated(TermKind::Parameter { name, bounds }, at);
        }
        let library = self.library(node);
        let library = library.filter(|(module, _)| TYPE_LIBRARIES.contains(&standard(module)));
        if let Some((_, own)) = library {
            return self.special(own, arguments, at, depth);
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
                _ => self.special(name, arguments, at, depth),
            };
        }
        if let Some(bound) = self.outline.type_variables.get(name).copied()
            && node.kind() == "identifier"
        {
            let bounds = self.bounds(bound);
            let name = name.to_owned();
            return terms::stated(TermKind::Parameter { name, bounds }, at);
        }
        let (path, last) = self.type_path(node);
        if depth.is_told
            && let Some((written, span)) = last
        {
            self.refer(
                ReferenceRole::Type,
                written,
                Target::Path(path.clone()),
                span,
            );
        }
        let arguments = self.all_types(arguments, depth);
        terms::named(path, arguments, at)
    }

    /// The type of an instance of the class that a value names. A name that the file gives another
    /// value may hold another class by then.
    pub(super) fn instance_of(&mut self, class: Node<'t>) -> Term {
        if class.kind() == "identifier" && self.is_given_anew(self.source.text(class)) {
            return terms::unknown(self.source.span(class));
        }
        self.annotation(class, Depth::UNTOLD)
    }

    fn all_types(&mut self, nodes: &[Node<'_>], depth: Depth) -> Vec<Term> {
        let kept = nodes.iter().take(MOST_TERM_NODES);
        kept.map(|node| self.annotation(*node, depth.deeper()))
            .collect()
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

    /// A type of the language or of its library.
    fn special(&mut self, name: &str, arguments: &[Node<'_>], at: Span, depth: Depth) -> Term {
        let unknown = || terms::unknown(at);
        let first = arguments.first().copied();
        let holding = HOLDING.iter().find(|(written, _)| *written == name);
        if let Some((_, kind)) = holding {
            let arguments = self.all_types(arguments, depth);
            return terms::nameless(kind, arguments, at);
        }
        match name {
            "Optional" => {
                let Some(first) = first else {
                    return unknown();
                };
                let term = self.annotation(first, depth.deeper());
                terms::union([term, terms::null(at)], at).unwrap_or_else(unknown)
            }
            "Union" => {
                let all = self.all_types(arguments, depth);
                terms::union(all, at).unwrap_or_else(unknown)
            }
            "Annotated" | "ClassVar" | "Final" | "Required" | "NotRequired" | "ReadOnly" => {
                first.map_or_else(unknown, |first| self.annotation(first, depth.deeper()))
            }
            "Type" | "type" => first.map_or_else(unknown, |first| {
                terms::class(self.annotation(first, depth.deeper()))
            }),
            "Callable" => {
                // The types of the parameters are not a part of what a function gives, and their
                // names are still uses.
                if let Some(list) = first.map(only_of_type) {
                    for parameter in parts(list) {
                        self.annotation(parameter, depth.deeper());
                    }
                }
                let result = arguments.get(1);
                let result =
                    result.map_or_else(unknown, |result| self.annotation(*result, depth.deeper()));
                terms::function(result, at, Origin::Declared)
            }
            "Awaitable" | "Coroutine" => {
                let all = self.all_types(arguments, depth);
                all.into_iter()
                    .last()
                    .map_or_else(unknown, |result| terms::coroutine(result, at))
            }
            "Self" => terms::stated(TermKind::This, at),
            "LiteralString" => terms::builtin("str", at),
            _ => unknown(),
        }
    }

    /// Where the name of a type leads, with its last part as it stands in the text.
    pub(super) fn type_path<'n>(&mut self, node: Node<'n>) -> (NamePath, Option<(&'t str, Span)>) {
        let written = self.source.text(node);
        let mut chain = Vec::new();
        let mut inner = node;
        while inner.kind() == "attribute" && chain.len() < DEEPEST_TERM {
            let (Some(object), Some(attribute)) = (
                inner.child_by_field_name("object"),
                inner.child_by_field_name("attribute"),
            ) else {
                return (nowhere(written), None);
            };
            chain.push(attribute);
            inner = object;
        }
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
        let mut module = match module {
            Some(module) => module,
            // An imported name that a name is taken of is read as a module.
            None => match path.candidates.as_slice() {
                [first] if first.ground == NameGround::Import => {
                    joined(&first.module, &first.name)?
                }
                _ => return None,
            },
        };
        for name in between {
            module = joined(&module, &name)?;
        }
        Some(module)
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

/// What a `type` node holds, or the node itself.
fn only_of_type(node: Node<'_>) -> Node<'_> {
    only(node).filter(|_| node.kind() == "type").unwrap_or(node)
}
