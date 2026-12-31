//! What a file declares, block by block, and which variables each function changes where.
//!
//! A name may stand before its declaration, a value may come into a loop from its end, and a function
//! may change a variable of the one around it. So the tree is gone through once for the names, and
//! then what is done to them is held against the blocks that they are seen from.

mod captures;
mod changes;
mod imports;
mod names;
mod offers;

use std::collections::HashMap;
use std::ops::Range;

use tree_sitter::Node;
use yw_code_model::facts::ModuleRef;
use yw_code_model::names::Directory;
use yw_code_model::reader::Budget;

use super::written::{Holds, holds, inner};
use crate::parts::source::Source;
use crate::parts::walk::{Walked, walk};
use captures::Captures;
pub(super) use changes::Change;
use changes::Changes;
pub(super) use imports::{imported, taken_names};
use names::Learning;
use offers::Offers;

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
    /// The namespace of the same name, which adds what it exports to what this declares.
    pub(super) beside: Option<usize>,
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
    changes: Changes,
    captures: Captures,
    offers: Offers<'t>,
    /// How many things are declared by each name that a search in the file would find.
    namesakes: HashMap<&'t str, usize>,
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
        let mut learning = Learning::new(source, directory, hears);
        match walk(root, &mut learning, budget) {
            Walked::Stopped => None,
            Walked::Whole | Walked::Ended => Some(learning.finish()),
        }
    }

    /// What an assignment gives. In `a = b = c` it is `c` for both.
    pub(super) fn value_of(&self, assignment: Node<'t>, source: &Source<'t>) -> Option<Node<'t>> {
        self.offers.value(assignment, source)
    }

    /// The assignment that declares what is written out at the end of a chain; none when that has a
    /// name already.
    pub(super) fn declaring(&self, value: Node<'t>) -> Option<Node<'t>> {
        self.offers.declaring(value)
    }

    /// Whether an assignment or a call puts something where nobody finds it.
    pub(super) fn is_lost(&self, node: Node<'t>) -> bool {
        self.offers.is_lost(node)
    }

    /// Whether code passes on anything under a name.
    pub(super) fn is_given(&self, name: &str) -> bool {
        self.offers.is_given(name)
    }

    /// Whether a name that is passed on may stand for something else than its only value.
    pub(super) fn is_open(&self, name: &str) -> bool {
        self.offers.is_open(name)
    }

    /// Whether the name may stand for something that no value of it tells.
    pub(super) fn is_unsure(&self, name: &str) -> bool {
        self.offers.is_unsure(name)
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

    /// A type or a value that a namespace holds. A type and a value may have one name and be two
    /// things.
    pub(super) fn held(&self, space: usize, is_type: bool, name: &str) -> Option<BindingId> {
        let names = &self.spaces.get(space)?.names;
        names.get(&(is_type, name)).copied()
    }

    /// Whether a namespace gives others a type or a value under a name.
    pub(super) fn gives(&self, space: usize, is_type: bool, name: &str) -> bool {
        match self
            .held(space, is_type, name)
            .and_then(|id| self.binding(id))
        {
            Some(own) => own.is_exported,
            // One that is written as `A.B` is declared by no name of its own.
            None => self.space_of_name(space, name).is_some(),
        }
    }

    /// Whether a namespace gives others anything that is there when the code runs.
    pub(super) fn gives_values(&self, space: usize) -> bool {
        let Some(own) = self.spaces.get(space) else {
            return false;
        };
        let mut values = own.names.iter().filter(|((is_type, _), _)| !is_type);
        let is_seen = |id: &BindingId| self.binding(*id).is_some_and(|own| own.is_exported);
        let is_unnamed = |name: &str| !own.names.contains_key(&(false, name));
        values.any(|(_, id)| is_seen(id))
            || self
                .inner
                .keys()
                .any(|(above, name)| *above == space && is_unnamed(name))
    }

    /// A namespace inside another one.
    pub(super) fn space_of_name(&self, above: usize, name: &str) -> Option<usize> {
        self.inner.get(&(above, name)).copied()
    }

    /// The variables of the functions around it that a function names which can run at any time.
    pub(super) fn captured(&self, function: Node<'_>) -> Vec<BindingId> {
        self.captures.of(function)
    }

    /// What a function changes within a part of the text, each once. A variable that only this part
    /// sees is left out.
    pub(super) fn changed_in(&self, function: usize, range: &Range<usize>) -> Vec<Change> {
        self.changes.within(function, range, &self.bindings)
    }

    /// Whether a search in the file for a name finds anything that it declares.
    pub(super) fn is_declared(&self, name: &str) -> bool {
        self.namesakes.contains_key(name)
    }

    /// Whether a search in the file for a name finds one thing alone.
    pub(super) fn is_only(&self, name: &str) -> bool {
        self.namesakes.get(name).is_none_or(|count| *count < 2)
    }
}

impl<'t> Binding<'t> {
    /// What a variable is given that makes it a declaration of another kind.
    pub(super) fn holds(&self, source: &Source<'t>) -> Option<Holds> {
        if !matches!(self.kind, Kind::Variable) {
            return None;
        }
        // Members are found in an object that nothing takes the place of.
        let is_there = |own: &Holds| !self.is_changed || !matches!(own, Holds::Object);
        holds(inner(self.value?, source)).filter(is_there)
    }

    /// Whether it is a class by what declares it.
    pub(super) fn is_class(&self, source: &Source<'t>) -> bool {
        matches!(self.kind, Kind::Class) || matches!(self.holds(source), Some(Holds::Class))
    }

    /// Whether its name leads to what declares it. A declaration says itself that its name may stand
    /// for something else, and nothing can say that of what is declared in another file.
    pub(super) const fn is_lasting(&self) -> bool {
        matches!(self.kind, Kind::Variable | Kind::Function | Kind::Class) || !self.is_changed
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
            | Kind::Import(_)
            | Kind::Parameter(_)
            | Kind::Said
            | Kind::Hidden => true,
            Kind::Variable | Kind::Function | Kind::Namespace(_) => false,
        }
    }
}
