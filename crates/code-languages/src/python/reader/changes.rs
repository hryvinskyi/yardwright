//! What a part of the text may have changed by the time that it was run.

use std::collections::HashSet;
use std::ops::Range;

use tree_sitter::Node;

use super::super::outline::Kind;
use super::super::written::read_by_target;
use super::Reader;
use crate::parts::checks::Check;

/// Drops the checks that speak of a value which is no longer there.
pub(super) fn drop_changed(checks: &mut Vec<Check<'_>>, changed: &HashSet<&str>) {
    checks.retain(|check| !changed.contains(check.name));
}

impl<'t> Reader<'t, '_> {
    /// The block that a change here belongs to. A comprehension has only the names that it goes
    /// through: whatever else is given a value in it is a name of what is around it.
    fn changed_block(&self) -> Option<usize> {
        let mut around = self.blocks.iter().rev();
        let block = around.find(|block| {
            let own = self.outline.block(**block);
            own.is_none_or(|own| own.kind != Kind::Comprehension)
        });
        block.copied()
    }

    /// The names that a part of the present function gives other values.
    pub(super) fn changed_in(&self, range: Range<usize>) -> HashSet<&'t str> {
        let block = self.changed_block();
        block.map_or_else(HashSet::new, |block| self.outline.changed_in(block, range))
    }

    /// Doubts everything that may be given a value in a part of the text.
    pub(super) fn widen(&mut self, range: Range<usize>) {
        if !self.scopes.is_deep() {
            let changed = self.changed_in(range);
            self.widen_changed(&changed);
        }
    }

    /// Doubts everything that a statement may give a value when one of its targets reads any of it: the
    /// text does not tell whether that is read before or behind.
    pub(super) fn widen_for_target(&mut self, target: Node<'t>, statement: Range<usize>) {
        let read = read_by_target(target, self.source);
        if read.is_empty() || self.scopes.is_deep() {
            return;
        }
        let changed = self.changed_in(statement);
        if !read.is_disjoint(&changed) {
            self.widen_changed(&changed);
        }
    }

    pub(super) fn widen_changed(&mut self, changed: &HashSet<&'t str>) {
        if self.scopes.is_deep() {
            return;
        }
        for name in changed {
            if self.scopes.knows(name) {
                self.scopes.widen(name);
            }
        }
    }
}
