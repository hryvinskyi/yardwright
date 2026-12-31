//! A document as a tree of its parts, whatever format it is written in.
//!
//! The parts stand in one list and name each other by their places in it. A part that a document
//! names several times stands there once, so that the tree is never larger than its text.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::Display;
use std::ops::Range;

use yw_code_model::gaps::GapReason;

/// How deep lists and tables may stand in each other.
pub(super) const DEEPEST: usize = 128;

/// The most parts of one document.
const MOST_NODES: usize = 1_000_000;

/// The place of a part in the tree. What a part holds stands before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct NodeId(usize);

/// A part of a document.
#[derive(Debug)]
pub(super) enum Node<'t> {
    Text(Cow<'t, str>),
    /// A number, `true` or `false`, as it is written.
    Other(Cow<'t, str>),
    /// Nothing is stated: `null`, or a value that is left out.
    Nothing,
    List(Vec<NodeId>),
    Table(Table<'t>),
}

pub(super) type Table<'t> = BTreeMap<Cow<'t, str>, Entry>;

/// A value of a table.
#[derive(Debug, Clone)]
pub(super) struct Entry {
    /// Where its key stands.
    pub at: Range<usize>,
    pub value: NodeId,
}

/// The whole of a document.
#[derive(Debug)]
pub(super) struct Tree<'t> {
    nodes: Vec<Node<'t>>,
    root: NodeId,
}

/// Why a document cannot be read, and where that is seen.
#[derive(Debug)]
pub(super) struct Unreadable {
    pub reason: GapReason,
    pub at: Range<usize>,
    pub detail: String,
}

/// Why a part cannot be added to a tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(super) enum Refused {
    #[error("the document is nested too deep")]
    TooDeep,
    #[error("the document has too many parts")]
    TooMany,
    #[error("a list or a table ends that never began")]
    NotBegun,
}

/// Makes a tree of the parts of a document as they follow each other in the text.
#[derive(Debug, Default)]
pub(super) struct Builder<'t> {
    nodes: Vec<Node<'t>>,
    open: Vec<Open<'t>>,
    root: Option<NodeId>,
}

/// A list or a table whose end was not met yet.
#[derive(Debug)]
enum Open<'t> {
    List(Vec<NodeId>),
    Table {
        entries: Table<'t>,
        /// The key of the value that follows.
        key: Option<(Cow<'t, str>, Range<usize>)>,
    },
}

impl NodeId {
    pub(super) const fn place(self) -> usize {
        self.0
    }
}

impl Unreadable {
    pub(super) fn grammar(error: &impl Display, at: Range<usize>) -> Self {
        Self {
            reason: GapReason::GrammarError,
            at,
            detail: error.to_string(),
        }
    }

    pub(super) fn refused(refused: Refused, at: Range<usize>) -> Self {
        let reason = match refused {
            Refused::TooDeep | Refused::NotBegun => GapReason::GrammarError,
            Refused::TooMany => GapReason::TooManyFacts,
        };
        Self {
            reason,
            at,
            detail: refused.to_string(),
        }
    }
}

impl<'t> Tree<'t> {
    pub(super) const fn root(&self) -> NodeId {
        self.root
    }

    /// Every part, each behind those that it holds.
    pub(super) fn nodes(&self) -> impl Iterator<Item = &Node<'t>> {
        self.nodes.iter()
    }

    pub(super) fn node(&self, id: NodeId) -> Option<&Node<'t>> {
        self.nodes.get(id.0)
    }

    pub(super) fn table(&self, id: NodeId) -> Option<&Table<'t>> {
        match self.node(id)? {
            Node::Table(table) => Some(table),
            Node::Text(_) | Node::Other(_) | Node::Nothing | Node::List(_) => None,
        }
    }

    pub(super) fn list(&self, id: NodeId) -> Option<&[NodeId]> {
        match self.node(id)? {
            Node::List(items) => Some(items),
            Node::Text(_) | Node::Other(_) | Node::Nothing | Node::Table(_) => None,
        }
    }

    /// A text, or a number as it is written.
    pub(super) fn text(&self, id: NodeId) -> Option<&str> {
        match self.node(id)? {
            Node::Text(text) | Node::Other(text) => Some(text),
            Node::Nothing | Node::List(_) | Node::Table(_) => None,
        }
    }

    /// The value of a key, when the part is a table that has it.
    pub(super) fn get(&self, id: NodeId, key: &str) -> Option<&Entry> {
        self.table(id)?.get(key)
    }

    /// The text of a key, when the part is a table that has one there.
    pub(super) fn text_of(&self, id: NodeId, key: &str) -> Option<&str> {
        self.text(self.get(id, key)?.value)
    }
}

impl<'t> Builder<'t> {
    /// Adds a part that stands nowhere yet.
    ///
    /// # Errors
    /// [`Refused::TooMany`] when the tree is full.
    pub(super) fn add(&mut self, node: Node<'t>) -> Result<NodeId, Refused> {
        if self.nodes.len() == MOST_NODES {
            return Err(Refused::TooMany);
        }
        let id = NodeId(self.nodes.len());
        self.nodes.push(node);
        Ok(id)
    }

    /// Puts a part where the reading is: under the key that was read last, at the end of the list,
    /// or as the whole document.
    pub(super) fn put(&mut self, id: NodeId) {
        match self.open.last_mut() {
            None => self.root = Some(id),
            Some(Open::List(items)) => items.push(id),
            Some(Open::Table { entries, key }) => {
                if let Some((name, at)) = key.take() {
                    entries.insert(name, Entry { at, value: id });
                }
            }
        }
    }

    /// Begins a list or a table.
    ///
    /// # Errors
    /// [`Refused::TooDeep`] when it stands in too many others.
    pub(super) fn begin(&mut self, is_table: bool) -> Result<(), Refused> {
        if self.open.len() == DEEPEST {
            return Err(Refused::TooDeep);
        }
        self.open.push(if is_table {
            Open::Table {
                entries: Table::new(),
                key: None,
            }
        } else {
            Open::List(Vec::new())
        });
        Ok(())
    }

    /// Ends the innermost list or table and adds it. It stands nowhere yet.
    ///
    /// # Errors
    /// [`Refused`] when there is none, or the tree is full.
    pub(super) fn end(&mut self) -> Result<NodeId, Refused> {
        let node = match self.open.pop().ok_or(Refused::NotBegun)? {
            Open::List(items) => Node::List(items),
            Open::Table { entries, .. } => Node::Table(entries),
        };
        self.add(node)
    }

    pub(super) fn key(&mut self, name: Cow<'t, str>, at: Range<usize>) {
        if let Some(Open::Table { key, .. }) = self.open.last_mut() {
            *key = Some((name, at));
        }
    }

    /// Whether the next part is the key of a table.
    pub(super) fn awaits_key(&self) -> bool {
        matches!(self.open.last(), Some(Open::Table { key: None, .. }))
    }

    pub(super) const fn has_root(&self) -> bool {
        self.root.is_some()
    }

    /// The tree; none when nothing was put anywhere.
    pub(super) fn finish(self) -> Option<Tree<'t>> {
        Some(Tree {
            root: self.root?,
            nodes: self.nodes,
        })
    }
}
