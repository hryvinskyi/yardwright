//! A walk through a tree that needs no room on the stack of the program.

#[cfg(test)]
#[path = "walk_tests.rs"]
mod tests;

use tree_sitter::{Node, TreeCursor};
use yw_code_model::reader::Budget;

/// How many nodes are gone through between two questions to the budget.
const NODES_BETWEEN_QUESTIONS: u32 = 1024;

/// A node that the walk is inside of.
#[derive(Debug)]
pub struct Open<'t, G> {
    /// The node.
    pub node: Node<'t>,
    /// What it is of the node above it.
    pub field: Option<&'t str>,
    /// What its children gave so far.
    pub parts: Vec<Part<'t, G>>,
}

/// What a child gave.
#[derive(Debug)]
pub struct Part<'t, G> {
    /// The child.
    pub node: Node<'t>,
    /// What it is of its node.
    pub field: Option<&'t str>,
    /// What it gave.
    pub gives: G,
}

/// Where the walk goes from a node.
#[derive(Debug, Clone, Copy)]
pub enum Way<'t> {
    /// Through its children, and out of it.
    Into,
    /// Past it, as if it were not there.
    Past,
    /// Through this node of another tree in place of its children, and out of it.
    Through(Node<'t>),
    /// Nowhere: the walk ends.
    End,
}

/// What is done at the nodes of a tree. Children come in the order of the text, those without a name
/// among them.
pub trait Visitor<'t> {
    /// What a node gives to the one above it.
    type Gives;

    /// The walk reached a node. `above` is the node that it is a child of.
    fn enter(
        &mut self,
        node: Node<'t>,
        field: Option<&'t str>,
        above: Option<&Open<'t, Self::Gives>>,
    ) -> Way<'t>;

    /// The walk leaves a node that it went into.
    fn leave(
        &mut self,
        left: Open<'t, Self::Gives>,
        above: Option<&Open<'t, Self::Gives>>,
    ) -> Option<Self::Gives>;
}

/// How a walk ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Walked {
    /// It saw every node that the visitor did not pass.
    Whole,
    /// The visitor ended it.
    Ended,
    /// The budget ended it.
    Stopped,
}

/// Goes through a tree.
pub fn walk<'t, V: Visitor<'t>>(root: Node<'t>, visitor: &mut V, budget: &dyn Budget) -> Walked {
    // One cursor for each tree that the walk is in; the last is where it stands.
    let mut cursors = vec![root.walk()];
    let mut open: Vec<Open<'t, V::Gives>> = Vec::new();
    let mut nodes = 0_u32;
    while let Some(cursor) = cursors.last_mut() {
        if nodes.is_multiple_of(NODES_BETWEEN_QUESTIONS) && budget.stop().is_some() {
            return Walked::Stopped;
        }
        nodes = nodes.wrapping_add(1);
        let (node, field) = (cursor.node(), cursor.field_name());
        match visitor.enter(node, field, open.last()) {
            Way::Into => {
                open.push(Open::new(node, field));
                if cursor.goto_first_child() {
                    continue;
                }
                close(&mut open, visitor);
            }
            Way::Through(other) => {
                open.push(Open::new(node, field));
                cursors.push(other.walk());
                continue;
            }
            Way::Past => {}
            Way::End => return Walked::Ended,
        }
        go_on(&mut cursors, &mut open, visitor);
    }
    Walked::Whole
}

/// Goes to the next node in the order of the text, out of those that have no more children.
fn go_on<'t, V: Visitor<'t>>(
    cursors: &mut Vec<TreeCursor<'t>>,
    open: &mut Vec<Open<'t, V::Gives>>,
    visitor: &mut V,
) {
    while let Some(cursor) = cursors.last_mut() {
        if cursor.goto_next_sibling() {
            return;
        }
        if !cursor.goto_parent() {
            // The tree is done, and with it the node that it stood for.
            cursors.pop();
        }
        close(open, visitor);
    }
}

fn close<'t, V: Visitor<'t>>(open: &mut Vec<Open<'t, V::Gives>>, visitor: &mut V) {
    let Some(left) = open.pop() else { return };
    let (node, field) = (left.node, left.field);
    if let Some(gives) = visitor.leave(left, open.last())
        && let Some(above) = open.last_mut()
    {
        above.parts.push(Part { node, field, gives });
    }
}

impl<'t, G> Open<'t, G> {
    fn new(node: Node<'t>, field: Option<&'t str>) -> Self {
        Self {
            node,
            field,
            parts: Vec::new(),
        }
    }

    /// What the child in this field gave.
    pub fn gave(&self, field: &str) -> Option<&G> {
        self.parts
            .iter()
            .find(|part| part.field == Some(field))
            .map(|part| &part.gives)
    }
}
