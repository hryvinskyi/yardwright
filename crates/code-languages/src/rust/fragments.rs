//! The arguments of macros that are known to take expressions, read as expressions.
//!
//! The grammar gives what stands in the brackets of a macro as loose tokens. The macros of the
//! standard library that format, print and compare take a list of expressions, so their tokens are
//! parsed once more as such a list.

use std::collections::HashMap;
use std::ops::Range;

use tree_sitter::{Node, Tree};
use yw_code_model::reader::Budget;

use super::library::{KnownMacro, is_package, macro_named};
use super::lookup::Lookup;
use super::outline::Outline;
use super::written::Written;
use crate::parts::source::Source;
use crate::parts::trees::TreeParser;

/// How deep calls of such macros are read inside each other. Each level parses its text once more.
pub(super) const DEEPEST: usize = 16;

/// The arguments of one call.
#[derive(Debug, Clone, Copy)]
pub(super) struct Fragment<'t> {
    /// The list, in a tree of its own.
    pub(super) arguments: Node<'t>,
    pub(super) known: KnownMacro,
}

/// The tree of the arguments of one call.
pub(super) struct Parsed {
    /// The id of the node of the call.
    call: usize,
    /// The scope that the call stands in.
    scope: usize,
    known: KnownMacro,
    tree: Tree,
    /// The bytes of the arguments with their brackets.
    bytes: Range<usize>,
}

/// The calls among `calls` whose arguments are known to be expressions, parsed as such. None when the
/// budget ended first.
pub(super) fn parse<'t>(
    calls: &[(Node<'t>, usize)],
    outline: &Outline<'t>,
    parser: &mut TreeParser,
    source: &Source<'t>,
    budget: &dyn Budget,
) -> Option<Vec<Parsed>> {
    let lookup = Lookup::new(outline);
    let mut parsed = Vec::new();
    for (call, scope) in calls {
        let Some(known) = known(*call, *scope, &lookup, source) else {
            continue;
        };
        let Some(tokens) = tokens(*call).filter(|_| known.takes_expressions) else {
            continue;
        };
        if budget.stop().is_some() {
            return None;
        }
        parsed.push(Parsed {
            call: call.id(),
            scope: *scope,
            known,
            tree: parser.parse_part(source.all(), tokens, budget)?,
            bytes: tokens.byte_range(),
        });
    }
    Some(parsed)
}

/// What the standard library's macro of the name of a call does; none when the name is that of
/// another macro.
pub(super) fn known<'t>(
    call: Node<'t>,
    scope: usize,
    lookup: &Lookup<'t, '_>,
    source: &Source<'t>,
) -> Option<KnownMacro> {
    let path = Written::of(call.child_by_field_name("macro")?, source)?;
    match path.names().as_slice() {
        [name] => macro_named(name).filter(|_| lookup.is_ambient_macro(&path, scope)),
        [package, name] if is_package(package) => macro_named(name),
        _ => None,
    }
}

/// What stands in the brackets of a call.
pub(super) fn tokens(call: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = call.walk();
    call.named_children(&mut cursor)
        .find(|child| child.kind() == "token_tree")
}

impl Parsed {
    /// The list that the arguments are; none when they are none.
    fn arguments(&self) -> Option<Node<'_>> {
        let statement = self.tree.root_node().named_child(0)?;
        let mut cursor = statement.walk();
        let list = statement
            .named_children(&mut cursor)
            .find(|child| !child.is_extra())?;
        let is_list = matches!(
            list.kind(),
            "tuple_expression"
                | "parenthesized_expression"
                | "unit_expression"
                | "array_expression"
        );
        (is_list && !list.has_error() && list.byte_range() == self.bytes).then_some(list)
    }
}

/// The arguments that could be read as expressions, by the ids of the nodes of the calls.
#[derive(Debug, Default)]
pub(super) struct Fragments<'t>(HashMap<usize, Fragment<'t>>);

impl<'t> Fragments<'t> {
    /// Takes in what was parsed. Gives each list with the scope that it stands in.
    pub(super) fn add(&mut self, parsed: &'t [Parsed]) -> Vec<(Node<'t>, usize)> {
        let mut lists = Vec::new();
        for own in parsed {
            if let Some(arguments) = own.arguments() {
                let known = own.known;
                self.0.insert(own.call, Fragment { arguments, known });
                lists.push((arguments, own.scope));
            }
        }
        lists
    }

    pub(super) fn of(&self, call: Node<'_>) -> Option<Fragment<'t>> {
        self.0.get(&call.id()).copied()
    }

    pub(super) fn lists(&self) -> impl Iterator<Item = Node<'t>> {
        self.0.values().map(|own| own.arguments)
    }
}
