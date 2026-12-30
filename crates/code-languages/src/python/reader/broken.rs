//! The parts of a text that could not be parsed.

use tree_sitter::Node;
use yw_code_model::gaps::GapReason;

use super::Reader;
use crate::parts::walk::{Open, Visitor, Way, walk};

/// Looks for them in every node, those that are read by themselves or not at all among them.
#[derive(Default)]
struct Broken<'t> {
    found: Vec<Node<'t>>,
}

impl<'t> Visitor<'t> for Broken<'t> {
    type Gives = ();

    fn enter(
        &mut self,
        node: Node<'t>,
        _field: Option<&'t str>,
        _above: Option<&Open<'t, ()>>,
    ) -> Way<'t> {
        if node.is_error() || node.is_missing() {
            self.found.push(node);
            return Way::Past;
        }
        if node.has_error() {
            Way::Into
        } else {
            Way::Past
        }
    }

    fn leave(&mut self, _left: Open<'t, ()>, _above: Option<&Open<'t, ()>>) -> Option<()> {
        None
    }
}

impl<'t> Reader<'t, '_> {
    /// Leaves a gap for each such part. Its names are kept, so that a search for one of them does
    /// not claim that it is not there.
    pub(super) fn tell_broken(&mut self, root: Node<'t>) {
        let mut broken = Broken::default();
        walk(root, &mut broken, self.budget);
        for node in broken.found {
            self.gap(GapReason::GrammarError, self.source.span(node));
            self.keep_words(self.source.text(node));
        }
    }

    /// Keeps the names in a text that is not read.
    pub(super) fn keep_words(&mut self, text: &str) {
        for word in text.split(|letter: char| {
            letter.is_ascii() && !letter.is_ascii_alphanumeric() && letter != '_'
        }) {
            if !word.starts_with(|letter: char| letter.is_ascii_digit()) {
                self.facts.word(word);
            }
        }
    }
}
