//! Parsing.

use std::ops::ControlFlow;

use tree_sitter::{Language, LanguageError, Node, ParseOptions, ParseState, Parser, Tree};
use yw_code_model::reader::Budget;

/// A parser of one grammar.
pub struct TreeParser(Parser);

impl TreeParser {
    /// A parser of this grammar.
    ///
    /// # Errors
    /// [`LanguageError`] when the grammar was built for another version of the parser.
    pub fn new(grammar: &Language) -> Result<Self, LanguageError> {
        let mut parser = Parser::new();
        parser.set_language(grammar)?;
        Ok(Self(parser))
    }

    /// The tree of a text; none when the budget ended first.
    pub fn parse(&mut self, text: &str, budget: &dyn Budget) -> Option<Tree> {
        let mut ask = |_: &ParseState| match budget.stop() {
            Some(_) => ControlFlow::Break(()),
            None => ControlFlow::Continue(()),
        };
        let bytes = text.as_bytes();
        let mut read = |at: usize, _| bytes.get(at..).unwrap_or_default();
        let options = ParseOptions::new().progress_callback(&mut ask);
        let tree = self.0.parse_with_options(&mut read, None, Some(options));
        if tree.is_none() {
            // Otherwise the next text would be read as the rest of this one.
            self.0.reset();
        }
        tree
    }

    /// The tree of the part of a text that a node covers, as if nothing else were in it. The offsets
    /// are those in the whole text. None when the budget ended first.
    pub fn parse_part(&mut self, text: &str, part: Node<'_>, budget: &dyn Budget) -> Option<Tree> {
        self.0.set_included_ranges(&[part.range()]).ok()?;
        let tree = self.parse(text, budget);
        // No range is the whole text, and that one is always taken.
        self.0.set_included_ranges(&[]).ok()?;
        tree
    }
}
