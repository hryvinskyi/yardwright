//! The names that each block of a file binds, and in what way.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use tree_sitter::Node;
use yw_code_model::facts::ModuleRef;

use super::super::written::parts;
use super::Reading;
use crate::parts::limits::MOST_CANDIDATES;

/// What one import binds.
#[derive(Debug, Clone)]
pub(in crate::python) struct Imported<'t> {
    /// The module it is taken from; none when the dots lead above the repository.
    pub(in crate::python) from: Option<ModuleRef>,
    /// What it is called there.
    pub(in crate::python) name: &'t str,
    /// The module that the name stands for, when the text says that it is one.
    pub(in crate::python) module: Option<ModuleRef>,
}

/// What a block does with a name.
#[derive(Debug, Clone)]
pub(in crate::python) enum What<'t> {
    Function {
        is_overload: bool,
    },
    Class,
    Value,
    /// A `del`, behind which it holds nothing.
    Deleted,
    Import(Imported<'t>),
}

/// All that a block does with one name, kept so that asking of it costs the same however often the
/// name is bound.
#[derive(Debug, Default)]
pub(in crate::python) struct Bound<'t> {
    /// How often the name is given a value.
    pub(in crate::python) values: usize,
    /// Whether it is the name of a function or of a class.
    pub(in crate::python) is_defined: bool,
    /// Whether a function of the name is no signature of an overload.
    pub(in crate::python) has_implementation: bool,
    /// What is imported under it: no more than one past what a name may lead to, which tells that
    /// there are too many.
    pub(in crate::python) imports: Vec<Imported<'t>>,
    pub(in crate::python) is_deleted: bool,
    /// Whether something is imported under it behind a function or a class of the name.
    is_imported_behind: bool,
    /// Where it is bound last.
    pub(in crate::python) last: usize,
}

impl<'t> Bound<'t> {
    fn take(&mut self, what: What<'t>, at: usize) {
        self.last = self.last.max(at);
        match what {
            What::Function { is_overload } => {
                self.is_defined = true;
                self.has_implementation |= !is_overload;
            }
            What::Class => self.is_defined = true,
            What::Value => self.values += 1,
            What::Deleted => self.is_deleted = true,
            What::Import(import) => {
                self.is_imported_behind |= self.is_defined;
                if self.imports.len() <= MOST_CANDIDATES {
                    self.imports.push(import);
                }
            }
        }
    }

    /// Whether the name is that of a function, a class or something imported that is also given a
    /// value, which then stands in its place.
    pub(in crate::python) fn is_replaced(&self) -> bool {
        self.values > 0 && (self.is_defined || !self.imports.is_empty())
    }
}

/// What a block of the text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::python) enum Kind {
    Module,
    Function,
    Class,
    Lambda,
    Comprehension,
}

/// The names of one module, function, class, lambda or comprehension.
#[derive(Debug)]
pub(in crate::python) struct Block<'t> {
    pub(in crate::python) kind: Kind,
    pub(in crate::python) bindings: HashMap<&'t str, Bound<'t>>,
    /// The names that are those of the module.
    pub(in crate::python) globals: HashSet<&'t str>,
    /// The names that are those of a function around.
    pub(in crate::python) nonlocals: HashSet<&'t str>,
    /// The names that functions inside give values.
    pub(in crate::python) shared: HashSet<&'t str>,
    /// Where which name is given a value, in the order of the text.
    pub(super) changes: Vec<(usize, Cow<'t, str>)>,
    /// The name of a function.
    pub(super) name: &'t str,
    /// The name by which a method names its object or its class.
    pub(in crate::python) receiver: Option<&'t str>,
}

impl<'t> Block<'t> {
    fn new(kind: Kind, name: &'t str) -> Self {
        Self {
            kind,
            bindings: HashMap::new(),
            globals: HashSet::new(),
            nonlocals: HashSet::new(),
            shared: HashSet::new(),
            changes: Vec::new(),
            name,
            receiver: None,
        }
    }

    /// How often the block gives a name a value.
    pub(in crate::python) fn values(&self, name: &str) -> usize {
        self.bindings.get(name).map_or(0, |own| own.values)
    }

    /// How often the name is given a value or loses the one it has.
    pub(in crate::python) fn writes(&self, name: &str) -> usize {
        let own = self.bindings.get(name);
        own.map_or(0, |own| own.values + usize::from(own.is_deleted))
    }

    pub(in crate::python) fn is_replaced(&self, name: &str) -> bool {
        self.bindings.get(name).is_some_and(Bound::is_replaced)
    }

    /// Whether the name of a function or of a class of the block may stand for something else while
    /// the program runs: it is given a value, taken away or imported anew, here or by a function
    /// inside.
    pub(in crate::python) fn is_rebound(&self, name: &str) -> bool {
        self.bindings.get(name).is_some_and(|own| {
            let is_written = own.values > 0 || own.is_deleted || self.shared.contains(name);
            own.is_defined && (is_written || own.is_imported_behind)
        })
    }
}

impl<'t> Reading<'_, 't> {
    /// Where a name that the present place binds belongs: the module for one that is called global.
    pub(super) fn binder(&self, name: &str) -> Option<usize> {
        let current = *self.open.last()?;
        let is_global = self.current()?.globals.contains(name);
        if is_global {
            self.open.first().copied()
        } else {
            Some(current)
        }
    }

    pub(super) fn bind_at(&mut self, block: usize, name: &'t str, what: What<'t>, at: usize) {
        let Some(block) = self.outline.blocks.get_mut(&block) else {
            return;
        };
        if matches!(what, What::Value | What::Deleted) {
            block.changes.push((at, Cow::Borrowed(name)));
        }
        block.bindings.entry(name).or_default().take(what, at);
    }

    pub(super) fn bind(&mut self, name: &'t str, what: What<'t>, at: usize) {
        if let Some(block) = self.binder(name) {
            self.bind_at(block, name, what, at);
        }
    }

    pub(super) fn open_block(&mut self, node: Node<'t>, kind: Kind, name: &'t str) {
        self.open.push(node.id());
        self.outline
            .blocks
            .insert(node.id(), Block::new(kind, name));
    }

    /// The names that a `nonlocal` statement gives to functions around.
    pub(super) fn nonlocal(&mut self, node: Node<'t>) {
        let names: Vec<&str> = parts(node)
            .into_iter()
            .map(|name| self.text(name))
            .collect();
        for block in self.open.iter().rev().skip(1) {
            if let Some(block) = self.outline.blocks.get_mut(block)
                && block.kind == Kind::Function
            {
                block.shared.extend(names.iter().copied());
            }
        }
        if let Some(block) = self.open.last()
            && let Some(block) = self.outline.blocks.get_mut(block)
        {
            block.nonlocals.extend(names);
        }
    }

    pub(super) fn global(&mut self, node: Node<'t>) {
        let names: Vec<&str> = parts(node)
            .into_iter()
            .map(|name| self.text(name))
            .collect();
        if let Some(block) = self.open.last()
            && let Some(block) = self.outline.blocks.get_mut(block)
        {
            block.globals.extend(names);
        }
    }
}
