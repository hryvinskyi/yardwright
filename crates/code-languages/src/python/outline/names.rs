//! The names that each block of a file binds, and in what way.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use tree_sitter::Node;
use yw_code_model::facts::ModuleRef;

use super::super::written::parts;
use super::Reading;
use super::objects::Run;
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

/// What a name is given, as far as the statement that gives it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::python) enum Given {
    /// Nothing: only its type is stated.
    Nothing,
    /// `None`.
    Null,
    /// Something that is no type.
    NoType,
    /// Anything, which may be a type.
    Anything,
}

/// What a block does with a name.
#[derive(Debug, Clone)]
pub(in crate::python) enum What<'t> {
    Function {
        is_overload: bool,
    },
    Class,
    Value(Given),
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
    /// Whether it is the name of a class, or of a value that may be one.
    may_be_class: bool,
    /// Whether a function of the name is no signature of an overload.
    pub(in crate::python) has_implementation: bool,
    /// What is imported under it: no more than one past what a name may lead to, which tells that
    /// there are too many.
    pub(in crate::python) imports: Vec<Imported<'t>>,
    pub(in crate::python) is_deleted: bool,
    /// Whether something is imported under it behind a function or a class of the name.
    is_imported_behind: bool,
    /// Where something is imported under it last.
    pub(super) last_import: Option<usize>,
    /// Where the module binds it last in a statement that runs whenever the module does.
    pub(super) always: Option<usize>,
    /// Where it is bound last.
    pub(in crate::python) last: usize,
    /// Where it is bound last whatever else holds.
    surely: Option<usize>,
    /// Where it is bound in a part of the module that runs only sometimes, with that part. Past a
    /// limit none is added, and what stands there counts as not sure.
    sometimes: Vec<(usize, Range<usize>)>,
}

impl<'t> Bound<'t> {
    fn take(&mut self, what: What<'t>, at: usize, only_in: Option<Range<usize>>) {
        self.last = self.last.max(at);
        match only_in {
            None => self.surely = self.surely.max(Some(at)),
            Some(part) if self.sometimes.len() < MOST_CANDIDATES => {
                self.sometimes.push((at, part));
            }
            Some(_) => {}
        }
        match what {
            What::Function { is_overload } => {
                self.is_defined = true;
                self.has_implementation |= !is_overload;
            }
            What::Class => {
                self.is_defined = true;
                self.may_be_class = true;
            }
            What::Value(given) => {
                self.values += 1;
                self.may_be_class |= match given {
                    Given::Anything => true,
                    Given::Nothing | Given::Null | Given::NoType => false,
                };
            }
            What::Deleted => self.is_deleted = true,
            What::Import(import) => {
                self.is_imported_behind |= self.is_defined;
                self.last_import = self.last_import.max(Some(at));
                if self.imports.len() <= MOST_CANDIDATES {
                    self.imports.push(import);
                }
            }
        }
    }

    /// Where the name is bound last by something that has run when a place is reached.
    pub(in crate::python) fn surely_bound(&self, seen_from: usize) -> Option<usize> {
        let same = self.sometimes.iter();
        let same = same.filter(|(_, part)| part.contains(&seen_from));
        self.surely.max(same.map(|(at, _)| *at).max())
    }

    /// Whether the name may be that of a type.
    pub(in crate::python) fn may_be_type(&self) -> bool {
        self.may_be_class || !self.imports.is_empty()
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
    pub(super) changes: Vec<(usize, &'t str)>,
    /// Where other code may run, in the order of the text.
    pub(super) runs: Vec<Run<'t>>,
    /// Where the body of a function or of a lambda begins.
    pub(super) body: usize,
    /// The attributes of its object that a method checks, each where it does so first.
    pub(in crate::python) checked: Vec<(&'t str, Node<'t>)>,
    /// The name of a function.
    pub(super) name: &'t str,
    /// The name by which a method names its object or its class.
    pub(in crate::python) receiver: Option<&'t str>,
}

impl<'t> Block<'t> {
    fn new(kind: Kind, name: &'t str, body: usize) -> Self {
        Self {
            kind,
            bindings: HashMap::new(),
            globals: HashSet::new(),
            nonlocals: HashSet::new(),
            shared: HashSet::new(),
            changes: Vec::new(),
            runs: Vec::new(),
            body,
            checked: Vec::new(),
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

    /// Whether the present function gives a name to the module.
    pub(super) fn is_given_to_module(&self, name: &str) -> bool {
        !self.is_at_module()
            && self
                .current()
                .is_some_and(|block| block.globals.contains(name))
    }

    pub(super) fn bind_at(&mut self, block: usize, name: &'t str, what: What<'t>, at: usize) {
        // Only a star import can have given a name of the module before something that may not run.
        let is_behind_star = self.is_at_module() && !self.outline.globs.is_empty();
        let only_in = self.standing.innermost();
        // What gives it a value is noted with the statement that does it.
        let is_sure = self.is_at_module()
            && only_in.is_none()
            && matches!(what, What::Function { .. } | What::Class | What::Import(_));
        let only_in = only_in.filter(|_| is_behind_star);
        let Some(block) = self.outline.blocks.get_mut(&block) else {
            return;
        };
        if matches!(what, What::Value(_) | What::Deleted) {
            block.changes.push((at, name));
        }
        let own = block.bindings.entry(name).or_default();
        own.take(what, at, only_in);
        if is_sure {
            own.always = own.always.max(Some(at));
        }
    }

    pub(super) fn bind(&mut self, name: &'t str, what: What<'t>, at: usize) {
        if let Some(block) = self.binder(name) {
            self.bind_at(block, name, what, at);
        }
    }

    pub(super) fn open_block(&mut self, node: Node<'t>, kind: Kind, name: &'t str) {
        self.open.push(node.id());
        let body = node.child_by_field_name("body").unwrap_or(node);
        let block = Block::new(kind, name, body.start_byte());
        self.outline.blocks.insert(node.id(), block);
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
