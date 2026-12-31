//! What a document is to hold, worked out from what it held and from what somebody made of that.

use sha2::{Digest, Sha256};

use yw_domain::document::{ContentDigest, DocumentKind, Editions, loses_much, straightened};
use yw_notes::{
    Edit, EditRefused, Marks, Note, Pair, Span, edited, merged, paired, replaced, with_edition,
};

use crate::error::{DocumentRefused, ShownParagraph, ShownParagraphs};
use crate::records::VersionContent;

/// What stands around a piece that yw writes by itself.
pub(super) const MARKS: Marks<'static> = Marks {
    begins: "yw:generated",
    ends: "/yw:generated",
};

/// The most paragraphs, and bytes of them, that a refusal names. The first one is always there.
const MOST_SHOWN: usize = 50;
const MOST_SHOWN_BYTES: usize = 64 * 1024;

/// What a version is to hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Content {
    pub(super) holds: VersionContent,
    pub(super) digest: ContentDigest,
    pub(super) size: u64,
    pub(super) was_straightened: bool,
}

/// What a change comes to.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Made {
    /// What the document is to hold; `None` when that is what it holds.
    pub(super) content: Option<Content>,
    /// What does not go into the document.
    pub(super) conflicts: Vec<Editions>,
    /// The file that a conflict is about.
    pub(super) beside: Option<Content>,
}

impl Content {
    /// Reads what was sent for a document of this kind.
    pub(super) fn read(kind: DocumentKind, sent: Vec<u8>) -> Result<Self, DocumentRefused> {
        if size_of(&sent) > kind.most_bytes() {
            return Err(DocumentRefused::TooLarge { kind });
        }
        match kind {
            DocumentKind::File => Ok(Self::file(sent)),
            DocumentKind::Note => {
                let text = String::from_utf8(sent).map_err(|_| DocumentRefused::NotText)?;
                let (text, was_straightened) = straightened(text);
                Ok(Self::text(text, was_straightened))
            }
        }
    }

    pub(super) fn file(bytes: Vec<u8>) -> Self {
        Self {
            digest: digest_of(&bytes),
            size: size_of(&bytes),
            holds: VersionContent::File(bytes),
            was_straightened: false,
        }
    }

    fn text(text: String, was_straightened: bool) -> Self {
        Self {
            digest: digest_of(text.as_bytes()),
            size: size_of(text.as_bytes()),
            holds: VersionContent::Text(text),
            was_straightened,
        }
    }

    /// A text that was put together, which can have become longer than one that is sent may be.
    fn put_together(text: String, was_straightened: bool) -> Result<Self, DocumentRefused> {
        let kind = DocumentKind::Note;
        let content = Self::text(text, was_straightened);
        if content.size > kind.most_bytes() {
            return Err(DocumentRefused::TooLarge { kind });
        }
        Ok(content)
    }
}

fn size_of(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).unwrap_or(u64::MAX)
}

fn digest_of(bytes: &[u8]) -> ContentDigest {
    ContentDigest::from_bytes(Sha256::digest(bytes).into())
}

/// A whole text that somebody made of `base`, put onto what the document says now: `current`, or `base`
/// itself when nobody changed it since.
pub(super) fn whole_text(
    base: &str,
    current: Option<&str>,
    sent: Content,
    accepts_loss: bool,
) -> Result<Made, DocumentRefused> {
    let VersionContent::Text(text) = &sent.holds else {
        return Err(DocumentRefused::NotText);
    };
    if !accepts_loss {
        refuse_loss(base, text)?;
    }
    let Some(current) = current.filter(|current| *current != base) else {
        let is_same = text == base;
        return Ok(Made {
            content: (!is_same).then_some(sent),
            ..Made::default()
        });
    };
    let merged = merged(&MARKS, base, current, text);
    let conflicts = merged.conflicts.iter().map(|conflict| Editions::Text {
        begins: u64::try_from(conflict.current.start).unwrap_or(u64::MAX),
        common: conflict.base.of(base).to_owned(),
        current: conflict.current.of(current).to_owned(),
        other: conflict.other.of(text).to_owned(),
    });
    let conflicts = conflicts.collect();
    let new = replaced(current, &merged.changes);
    Ok(Made {
        content: changed(current, new, sent.was_straightened)?,
        conflicts,
        beside: None,
    })
}

/// A file that somebody put in place of `base`, for a document that holds `current` now.
pub(super) fn whole_file(base: &ContentDigest, current: &ContentDigest, sent: Content) -> Made {
    if sent.digest == *base || sent.digest == *current {
        return Made::default();
    }
    if base == current {
        return Made {
            content: Some(sent),
            ..Made::default()
        };
    }
    let other = sent.digest.clone();
    Made {
        content: None,
        conflicts: vec![Editions::File { other }],
        beside: Some(sent),
    }
}

/// What the document says with the `edits` in it.
pub(super) fn by_paragraphs(
    current: &str,
    edits: Vec<Edit>,
) -> Result<Option<Content>, DocumentRefused> {
    let mut was_straightened = false;
    let mut straight = |text: String| {
        let (text, was_other) = straightened(text);
        was_straightened |= was_other;
        text
    };
    let edits: Vec<Edit> = edits
        .into_iter()
        .map(|edit| match edit {
            Edit::Replace { paragraph, text } => Edit::Replace {
                paragraph,
                text: straight(text),
            },
            Edit::After { paragraph, text } => Edit::After {
                paragraph,
                text: straight(text),
            },
            Edit::Under { headings, text } => Edit::Under {
                headings,
                text: straight(text),
            },
            Edit::Remove { paragraph } => Edit::Remove { paragraph },
        })
        .collect();
    let changes = edited(&MARKS, current, &edits).map_err(|refused| explained(current, refused))?;
    changed(current, replaced(current, &changes), was_straightened)
}

/// The other edition of a conflict, put into the place it stands against.
#[derive(Debug)]
pub(super) struct Edition {
    /// The text of the version that the conflict stands against.
    pub(super) against: String,
    /// Where the edition is in it that the document has.
    pub(super) place: Span,
    /// The one that it has not.
    pub(super) other: String,
}

impl Edition {
    /// What `current` says with the edition in it.
    pub(super) fn put_into(self, current: &str) -> Result<Option<Content>, DocumentRefused> {
        let Self {
            against,
            place,
            other,
        } = self;
        let taken = with_edition(&MARKS, &against, place, &other);
        let taken = replaced(&against, &[taken]);
        let merged = merged(&MARKS, &against, current, &taken);
        if !merged.conflicts.is_empty() {
            return Err(DocumentRefused::PlaceChanged);
        }
        changed(current, replaced(current, &merged.changes), false)
    }
}

/// The `new` text, unless it says the same.
fn changed(
    current: &str,
    new: String,
    was_straightened: bool,
) -> Result<Option<Content>, DocumentRefused> {
    if new == current {
        return Ok(None);
    }
    Content::put_together(new, was_straightened).map(Some)
}

/// Refuses a text that has too little of the one it was made of.
fn refuse_loss(base: &str, sent: &str) -> Result<(), DocumentRefused> {
    if sent.trim().is_empty() && !base.trim().is_empty() {
        return Err(DocumentRefused::AllLost);
    }
    let (old, new) = (Note::read(base, &MARKS), Note::read(sent, &MARKS));
    let pairs = paired((base, &old), (sent, &new)).into_iter();
    let gone = pairs.filter(|pair| matches!(pair, Pair::Gone(_))).count();
    let had = old.paragraphs.len();
    if loses_much(gone, had) {
        return Err(DocumentRefused::TextLost { gone, had });
    }
    Ok(())
}

/// Why the edits are not made, with what whoever asked for them needs to name the right place.
fn explained(text: &str, refused: EditRefused) -> DocumentRefused {
    let note = Note::read(text, &MARKS);
    match refused {
        EditRefused::ParagraphUnknown { edit, paragraphs } => DocumentRefused::ParagraphUnknown {
            edit,
            there: shown(text, &note, &paragraphs),
        },
        EditRefused::ParagraphAmbiguous { edit, paragraphs } => {
            DocumentRefused::ParagraphAmbiguous {
                edit,
                there: shown(text, &note, &paragraphs),
            }
        }
        EditRefused::HeadingUnknown { edit } => DocumentRefused::HeadingUnknown { edit },
        EditRefused::HeadingAmbiguous { edit, sections } => DocumentRefused::HeadingAmbiguous {
            edit,
            headings: sections
                .into_iter()
                .map(|section| titles(&note, Some(section)))
                .collect(),
        },
        EditRefused::NoText { edit } => DocumentRefused::EditEmpty { edit },
        EditRefused::Twice { edit } => DocumentRefused::EditTwice { edit },
        EditRefused::Spills => DocumentRefused::EditSpills,
    }
}

fn titles(note: &Note, section: Option<usize>) -> Vec<String> {
    let path = note.path(section).into_iter();
    path.map(str::to_owned).collect()
}

/// The paragraphs with these numbers, as many of them as a refusal holds.
fn shown(text: &str, note: &Note, numbers: &[usize]) -> ShownParagraphs {
    let found = numbers.iter().filter_map(|at| note.paragraphs.get(*at));
    let mut bytes = 0;
    let paragraphs: Vec<ShownParagraph> = found
        .take(MOST_SHOWN)
        .take_while(|paragraph| {
            let is_first = bytes == 0;
            bytes += paragraph.span.of(text).len();
            is_first || bytes <= MOST_SHOWN_BYTES
        })
        .map(|paragraph| ShownParagraph {
            fingerprint: paragraph.fingerprint,
            headings: titles(note, paragraph.section),
            nth: paragraph.nth,
            kind: paragraph.kind,
            text: paragraph.span.of(text).to_owned(),
        })
        .collect();
    ShownParagraphs {
        left_out: numbers.len() - paragraphs.len(),
        paragraphs,
    }
}

#[cfg(test)]
mod tests;
