//! The documents of a project as the routes answer them.

use serde::Serialize;

use yw_app::error::ShownParagraph;
use yw_notes::ParagraphKind;

/// A paragraph of a note, with all that a change of it has to name.
#[derive(Debug, Serialize)]
pub struct ParagraphView<'p> {
    /// The digest of what it says, whatever its lines and spaces are.
    pub fingerprint: String,
    /// The titles above it, from the outer one.
    pub headings: &'p [String],
    /// Which one it is of those that say the same under the same headings, the first being 0.
    pub nth: usize,
    /// What it is: `text`, `item`, `table`, `code`, `quote`, `footnote` or `html`.
    pub kind: &'static str,
    /// Its text.
    pub text: &'p str,
}

impl<'p> ParagraphView<'p> {
    /// The view of a paragraph.
    pub fn of(paragraph: &'p ShownParagraph) -> Self {
        Self {
            fingerprint: paragraph.fingerprint.to_string(),
            headings: &paragraph.headings,
            nth: paragraph.nth,
            kind: kind(paragraph.kind),
            text: &paragraph.text,
        }
    }
}

const fn kind(kind: ParagraphKind) -> &'static str {
    match kind {
        ParagraphKind::Text => "text",
        ParagraphKind::Item => "item",
        ParagraphKind::Table => "table",
        ParagraphKind::Code => "code",
        ParagraphKind::Quote => "quote",
        ParagraphKind::Footnote => "footnote",
        ParagraphKind::Html => "html",
    }
}
