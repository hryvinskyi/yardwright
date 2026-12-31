//! Which variables of the functions around it a function names.

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use super::BindingId;

/// The variables of the functions around it that a function names which can run at any time, by its
/// node.
#[derive(Debug, Default)]
pub(super) struct Captures(HashMap<usize, HashSet<BindingId>>);

/// The functions that can run at any time around a place, each with how many functions there are up
/// to it, and what they were found to name.
#[derive(Debug, Default)]
pub(super) struct Capturing {
    around: Vec<(usize, usize)>,
    found: Captures,
}

impl Captures {
    /// What a function names of those around it.
    pub(super) fn of(&self, function: Node<'_>) -> Vec<BindingId> {
        let own = self.0.get(&function.id());
        let mut own: Vec<_> = own.into_iter().flatten().copied().collect();
        own.sort_unstable();
        own
    }
}

impl Capturing {
    /// Goes into a function that is the `depth`th one.
    pub(super) fn enter(&mut self, depth: usize, function: usize) {
        self.around.push((depth, function));
    }

    /// Goes out of the `depth`th function.
    pub(super) fn leave(&mut self, depth: usize) {
        self.around.pop_if(|(own, _)| *own == depth);
    }

    /// Notes that a variable is named that has this many functions around it.
    pub(super) fn name(&mut self, id: BindingId, depth: usize) {
        if let Some((own, function)) = self.around.last()
            && depth < *own
        {
            self.found.0.entry(*function).or_default().insert(id);
        }
    }

    pub(super) fn finish(self) -> Captures {
        self.found
    }
}
