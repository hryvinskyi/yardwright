//! What a document is to hold, worked out from what it held and from what somebody made of that.

use sha2::{Digest, Sha256};

use yw_domain::document::{
    ContentDigest, Directory, DocumentKind, DocumentPath, DocumentVersion, Editions, loses_much,
    straightened,
};
use yw_notes::{
    Edit, EditRefused, Marks, Note, Pair, Replacement, Span, edited, merged, paired, place_before,
    replaced, with_edition,
};

use super::links::{Journey, Relinked, relinked};
use crate::error::{DocumentRefused, ShownParagraph, ShownParagraphs};
use crate::records::VersionContent;

/// What stands around a piece that yw writes by itself.
pub(super) const MARKS: Marks<'static> = Marks {
    begins: "yw:generated",
    ends: "/yw:generated",
};

/// How many paragraphs an answer holds, and how many bytes of them and of the titles above them. The first
/// paragraph is always there.
#[derive(Debug, Clone, Copy)]
pub(super) struct Room {
    pub(super) paragraphs: usize,
    pub(super) bytes: usize,
}

/// That of a refusal.
pub(super) const REFUSAL: Room = Room {
    paragraphs: 50,
    bytes: 64 * 1024,
};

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

    /// A text whose links got the present names of documents. Whatever length it comes to, it is kept.
    pub(super) fn relinked(text: String) -> Self {
        Self::text(text, false)
    }

    /// A text that several people wrote at the same time. Whatever length it comes to, it is kept.
    pub(super) fn gathered(text: String) -> Self {
        Self::text(text, false)
    }

    /// Reads a text that was written without a connection. Whatever length it has, it is taken: what the document
    /// has no room for waits in a conflict.
    pub(super) fn written_apart(text: String) -> Self {
        let (text, was_straightened) = straightened(text);
        Self::text(text, was_straightened)
    }

    /// A text that waits in a conflict. Whatever length it has, it is taken.
    pub(super) fn waiting(text: String) -> Self {
        Self::text(text, false)
    }

    /// What `latest`, the latest version of the document, holds, with the digest that it has of that.
    pub(super) fn as_before(latest: &DocumentVersion, digest: ContentDigest) -> Self {
        Self {
            holds: VersionContent::AsBefore,
            digest,
            size: latest.size,
            was_straightened: false,
        }
    }

    /// A text that was put together for a document that says `current`. It can have become longer than one that is
    /// sent may be, and is taken then when the document was no shorter.
    fn put_together(
        text: String,
        was_straightened: bool,
        current: &str,
    ) -> Result<Self, DocumentRefused> {
        require_length(&text, current)?;
        Ok(Self::text(text, was_straightened))
    }
}

/// Refuses a text that is longer than a note may be, unless the note says something as long already.
pub(super) fn require_length(text: &str, current: &str) -> Result<(), DocumentRefused> {
    let kind = DocumentKind::Note;
    let size = size_of(text.as_bytes());
    if size > kind.most_bytes() && size > size_of(current.as_bytes()) {
        return Err(DocumentRefused::TooLarge { kind });
    }
    Ok(())
}

fn size_of(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).unwrap_or(u64::MAX)
}

pub(super) fn digest_of(bytes: &[u8]) -> ContentDigest {
    ContentDigest::from_bytes(Sha256::digest(bytes).into())
}

/// What became of a document since the version that somebody goes out from.
#[derive(Debug)]
pub(super) struct Since {
    /// What it says now.
    current: String,
    /// Where it lay then.
    was: DocumentPath,
    /// Where it lies now.
    is: DocumentPath,
    /// What the links of the texts can mean.
    directory: Directory,
}

impl Since {
    pub(super) fn new(current: String, [was, is]: [DocumentPath; 2], directory: Directory) -> Self {
        Self {
            current,
            was,
            is,
            directory,
        }
    }

    /// What makes the links of `text`, which was written then, lead to the same documents by their present
    /// names. Without that, a paragraph in which yw rewrote a link would count as changed.
    fn relinked(&self, text: &str) -> Relinked {
        relinked(text, Journey::over(&self.directory, &self.was, &self.is))
    }

    /// The same for what the document says now.
    fn current(&self) -> Relinked {
        let journey = Journey::over(&self.directory, &self.is, &self.is);
        relinked(&self.current, journey)
    }
}

/// A whole text that somebody made of `base`, put onto what the document says now, or in place of `base` when
/// nobody changed the document since.
pub(super) fn whole_text(
    base: &str,
    since: Option<&Since>,
    sent: Content,
    accepts_loss: bool,
) -> Result<Made, DocumentRefused> {
    let VersionContent::Text(text) = &sent.holds else {
        return Err(DocumentRefused::NotText);
    };
    if !accepts_loss {
        refuse_loss(base, text)?;
    }
    let Some(since) = since else {
        let is_same = text == base;
        return Ok(Made {
            content: (!is_same).then_some(sent),
            ..Made::default()
        });
    };
    let [base, text] = [base, text].map(|text| replaced(text, &since.relinked(text).changes));
    let renamed = since.current().changes;
    let current = replaced(&since.current, &renamed);
    if base == current {
        let is_new = text != base && text != since.current;
        let content =
            is_new.then(|| Content::put_together(text, sent.was_straightened, &since.current));
        return Ok(Made {
            content: content.transpose()?,
            ..Made::default()
        });
    }
    let merged = merged(&MARKS, &base, &current, &text);
    let conflicts = merged.conflicts.iter().map(|conflict| {
        // The place is told by the version that the document has, in which links can say former names still.
        let place = place_before(&renamed, conflict.current);
        Editions::Text {
            begins: u64::try_from(place.start).unwrap_or(u64::MAX),
            common: conflict.base.of(&base).to_owned(),
            current: place.of(&since.current).to_owned(),
            other: conflict.other.of(&text).to_owned(),
        }
    });
    let conflicts = conflicts.collect();
    let new = with(&since.current, &current, &merged.changes);
    let content = new.map(|new| Content::put_together(new, sent.was_straightened, &since.current));
    Ok(Made {
        content: content.transpose()?,
        conflicts,
        beside: None,
    })
}

/// `current` with the `changes`; `None` when there are none, or when that is what `held` says.
fn with(held: &str, current: &str, changes: &[Replacement]) -> Option<String> {
    if changes.is_empty() {
        return None;
    }
    Some(replaced(current, changes)).filter(|new| new != held)
}

/// A whole text of which nobody knows what it was made from: it waits beside the one that the document has.
pub(super) fn unmerged(current: String, sent: Content) -> Result<Made, DocumentRefused> {
    let VersionContent::Text(other) = sent.holds else {
        return Err(DocumentRefused::NotText);
    };
    let differs = other != current;
    let whole = Editions::Text {
        begins: 0,
        common: String::new(),
        current,
        other,
    };
    Ok(Made {
        conflicts: differs.then_some(whole).into_iter().collect(),
        ..Made::default()
    })
}

/// A whole text that somebody made of `common`, for a note that was removed meanwhile.
pub(super) fn of_removed(common: String, sent: Content) -> Result<Made, DocumentRefused> {
    let VersionContent::Text(other) = sent.holds else {
        return Err(DocumentRefused::NotText);
    };
    let differs = other != common;
    let whole = Editions::Removed { common, other };
    Ok(Made {
        conflicts: differs.then_some(whole).into_iter().collect(),
        ..Made::default()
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
    let new = with(current, current, &changes);
    new.map(|new| Content::put_together(new, was_straightened, current))
        .transpose()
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
    /// What the document says with the edition in it.
    pub(super) fn put_into(self, since: &Since) -> Result<Option<Content>, DocumentRefused> {
        let Self {
            against,
            place,
            other,
        } = self;
        let taken = with_edition(&MARKS, &against, place, &other);
        let taken = replaced(&against, &[taken]);
        let texts = [against, taken];
        let [against, taken] = texts.map(|text| replaced(&text, &since.relinked(&text).changes));
        let current = replaced(&since.current, &since.current().changes);
        let merged = merged(&MARKS, &against, &current, &taken);
        if !merged.conflicts.is_empty() {
            return Err(DocumentRefused::PlaceChanged);
        }
        let new = with(&since.current, &current, &merged.changes);
        new.map(|new| Content::put_together(new, false, &since.current))
            .transpose()
    }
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
            there: shown(text, &note, &paragraphs, REFUSAL),
        },
        EditRefused::ParagraphAmbiguous { edit, paragraphs } => {
            DocumentRefused::ParagraphAmbiguous {
                edit,
                there: shown(text, &note, &paragraphs, REFUSAL),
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

/// The paragraphs with these numbers, as many of them as there is room for.
pub(super) fn shown(text: &str, note: &Note, numbers: &[usize], room: Room) -> ShownParagraphs {
    let mut paragraphs: Vec<ShownParagraph> = Vec::new();
    let mut bytes = 0;
    for paragraph in numbers.iter().filter_map(|at| note.paragraphs.get(*at)) {
        let path = note.path(paragraph.section);
        let said = paragraph.span.of(text);
        bytes += said.len() + path.iter().map(|title| title.len()).sum::<usize>();
        let is_full = paragraphs.len() == room.paragraphs || bytes > room.bytes;
        if is_full && !paragraphs.is_empty() {
            break;
        }
        paragraphs.push(ShownParagraph {
            fingerprint: paragraph.fingerprint,
            headings: path.into_iter().map(str::to_owned).collect(),
            nth: paragraph.nth,
            kind: paragraph.kind,
            text: said.to_owned(),
        });
    }
    ShownParagraphs {
        left_out: numbers.len() - paragraphs.len(),
        paragraphs,
    }
}

#[cfg(test)]
mod tests;
