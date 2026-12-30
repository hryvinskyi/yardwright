//! The parts of a module that run only sometimes, while a walk goes through them.

use std::ops::Range;

use tree_sitter::Node;
use yw_code_model::facts::Condition;

use crate::parts::limits::condition;
use crate::parts::source::Source;

/// How many conditions are told of one place.
const MOST_CONDITIONS: usize = 32;

/// A part of the text that runs only where something holds.
#[derive(Debug, Clone)]
pub(super) struct Under {
    range: Range<usize>,
    pub(super) condition: Condition,
}

impl Under {
    /// Whether a place stands in the same part, so that it runs only where this holds as well.
    pub(super) fn is_around(&self, at: usize) -> bool {
        self.range.contains(&at)
    }
}

/// The parts around the present node that run only sometimes, the outer ones first.
#[derive(Debug, Default)]
pub(super) struct Standing {
    around: Vec<(usize, Under)>,
}

impl Standing {
    /// The walk goes into a node of the module.
    pub(super) fn enter(&mut self, node: Node<'_>, above: Option<Node<'_>>, source: &Source<'_>) {
        let Some(above) = above else {
            return;
        };
        let text = match (node.kind(), above.kind()) {
            // Its own word does not say what did not hold.
            ("else_clause", _) => format!("else of {}", head(above, source)),
            (
                "block",
                "if_statement"
                | "elif_clause"
                | "while_statement"
                | "for_statement"
                | "with_statement"
                | "try_statement"
                | "except_clause"
                | "except_group_clause"
                | "case_clause",
            ) => head(above, source).to_owned(),
            _ => return,
        };
        let under = Under {
            range: node.byte_range(),
            condition: condition(&text),
        };
        self.around.push((node.id(), under));
    }

    /// The walk leaves a node.
    pub(super) fn leave(&mut self, node: Node<'_>) {
        self.around.pop_if(|(own, _)| *own == node.id());
    }

    pub(super) fn conditions(&self) -> Vec<Condition> {
        let told = self.around.iter().take(MOST_CONDITIONS);
        told.map(|(_, under)| under.condition.clone()).collect()
    }

    /// The parts that are around the present place.
    pub(super) fn around(&self) -> Vec<Under> {
        let told = self.around.iter().take(MOST_CONDITIONS);
        told.map(|(_, under)| under.clone()).collect()
    }

    /// The innermost of the parts, inside which all of them hold.
    pub(super) fn innermost(&self) -> Option<Range<usize>> {
        let (_, under) = self.around.last()?;
        Some(under.range.clone())
    }
}

/// What a statement or a clause says in front of its block.
pub(super) fn head<'s>(node: Node<'_>, source: &Source<'s>) -> &'s str {
    let mut cursor = node.walk();
    let colon = node
        .children(&mut cursor)
        .find(|child| child.kind() == ":")
        .map(|colon| colon.start_byte().saturating_sub(node.start_byte()));
    let text = source.text(node);
    let head = colon.and_then(|length| text.get(..length));
    head.unwrap_or(text).trim_end()
}
