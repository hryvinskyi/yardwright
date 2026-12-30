//! A document that is written in JSON.

use std::borrow::Cow;

use super::tree::{Builder, Node, Tree, Unreadable};
use crate::json_stream::{Broken, Part, Stream};

/// The tree of a text.
///
/// # Errors
/// [`Unreadable`] when it is no JSON, or over a limit.
pub(super) fn read(text: &str) -> Result<Tree<'_>, Unreadable> {
    let mut stream = Stream::new(text);
    let mut builder = Builder::default();
    loop {
        let part = stream.part();
        let at = stream.span();
        let Some(part) = part.map_err(|broken| Unreadable::grammar(&broken, at.clone()))? else {
            break;
        };
        let refused = |refused| Unreadable::refused(refused, at.clone());
        let id = match part {
            Part::Key(name) => {
                builder.key(name, at);
                continue;
            }
            Part::Begin { is_table } => {
                builder.begin(is_table).map_err(refused)?;
                continue;
            }
            Part::End => builder.end(),
            Part::Text(text) => builder.add(Node::Text(text)),
            Part::Other("null") => builder.add(Node::Nothing),
            Part::Other(own) => builder.add(Node::Other(Cow::Borrowed(own))),
        };
        builder.put(id.map_err(refused)?);
    }
    builder
        .finish()
        .ok_or_else(|| Unreadable::grammar(&Broken::NoJson, 0..0))
}
