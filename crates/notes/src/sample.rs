//! How the tests read a text.

use crate::{Marks, Note};

pub(crate) const MARKS: Marks<'static> = Marks {
    begins: "made:start",
    ends: "made:end",
};

/// Reads `text`, and holds the note to it: its parts are the whole text in whole lines, and everything it
/// found stands in it.
pub(crate) fn read(text: &str) -> Note {
    let note = Note::read(text, &MARKS);
    let parts: String = note.parts.iter().map(|part| part.span.of(text)).collect();
    assert_eq!(parts, text);
    let mut end = 0;
    for part in &note.parts {
        assert_eq!(part.span.start, end, "{part:?} of {text:?}");
        assert!(!part.span.is_empty(), "{part:?} of {text:?}");
        end = part.span.end;
        assert!(
            end == text.len() || text[..end].ends_with('\n'),
            "{part:?} of {text:?}"
        );
    }
    let spans = [
        note.sections
            .iter()
            .flat_map(|one| [one.heading, one.span])
            .collect::<Vec<_>>(),
        note.paragraphs.iter().map(|one| one.span).collect(),
        note.labels
            .iter()
            .flat_map(|one| [one.span, one.names])
            .collect(),
        note.links
            .iter()
            .flat_map(|one| [one.span, one.target_span])
            .collect(),
        note.links.iter().filter_map(|one| one.shown).collect(),
        note.front
            .iter()
            .flat_map(|front| front.entries.iter().map(|one| one.span))
            .collect(),
        note.mentions.iter().map(|one| one.span).collect(),
        note.regions
            .iter()
            .flat_map(|one| [one.span, one.inside])
            .collect(),
        note.faults.iter().map(|one| one.at).collect(),
    ];
    for span in spans.concat() {
        assert!(
            text.get(span.start..span.end).is_some(),
            "{span:?} of {text:?}"
        );
    }
    note
}
