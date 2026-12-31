//! Changes of a text as the pieces of it that become others.

use crate::place::Span;

/// What stands in place of a piece of a text. An empty piece is a place where something comes between.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    pub at: Span,
    pub text: String,
}

/// `text` with the `changes`, which stand in their order and apart from each other. One that does not, or
/// that is of another text, changes nothing.
pub fn replaced(text: &str, changes: &[Replacement]) -> String {
    let mut whole = String::with_capacity(text.len());
    let mut from = 0;
    for Replacement { at, text: new } in changes {
        let Some(before) = text
            .get(from..at.start)
            .filter(|_| text.is_char_boundary(at.end))
        else {
            continue;
        };
        whole.push_str(before);
        whole.push_str(new);
        from = at.end;
    }
    whole.push_str(text.get(from..).unwrap_or_default());
    whole
}
