//! Into which sections a note is cut, and what each of them is found by.

use std::ops::Range;

use sha2::{Digest as _, Sha256};

use yw_app::use_cases::NoteAt;
use yw_domain::document::{DocumentPath, DocumentRole};
use yw_domain::settings::KnowledgeSettings;
use yw_note_index::{Digest, Section};

/// The number of the rules in this file. Another one has every note worked out anew.
const RULES: u32 = 1;

/// How much of a section its vector is made of, in characters. What comes later is found by its words.
const OPENING: usize = 400;

/// A heading with what stands under it up to the next one, or what stands above the first one.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Cut<'t> {
    /// The headings that lead to it, its own one last.
    pub(crate) headings: Vec<&'t str>,
    /// Where it stands in the text, in bytes.
    pub(crate) place: Range<usize>,
    /// What it says, without its heading.
    pub(crate) says: &'t str,
}

/// The sections of `text`, which `read` was read from. There is one at least, so that a note without a word is
/// found by its name.
pub(crate) fn cut<'t>(text: &'t str, read: &'t NoteAt<'_>) -> Vec<Cut<'t>> {
    let note = &read.note;
    let starts = note.sections.iter().map(|section| section.heading.start);
    let ends = starts.clone().skip(1).chain([text.len()]);
    let of_heading = note.sections.iter().zip(ends).enumerate();
    let of_heading = of_heading.map(|(number, (section, end))| Cut {
        headings: note.path(Some(number)),
        place: section.heading.start..end,
        says: between(text, section.heading.end..end),
    });
    let above = 0..starts.clone().next().unwrap_or(text.len());
    let above = Cut {
        headings: Vec::new(),
        says: between(text, above.clone()),
        place: above,
    };
    let is_needed = !above.says.is_empty() || note.sections.is_empty();
    is_needed
        .then_some(above)
        .into_iter()
        .chain(of_heading)
        .collect()
}

fn between(text: &str, place: Range<usize>) -> &str {
    text.get(place).unwrap_or_default().trim()
}

/// What the index gets of each section of the note at `path`.
pub(crate) fn indexed(text: &str, read: &NoteAt<'_>, path: &DocumentPath) -> Vec<Section> {
    let sections = cut(text, read).into_iter();
    let sections = sections.map(
        |Cut {
             headings,
             place,
             says,
         }| {
            let mut above = vec![path.title()];
            above.extend(headings);
            let above = above.join(" > ");
            let opening: String = says.chars().take(OPENING).collect();
            Section {
                place,
                words: format!("{above}\n{says}"),
                opening: format!("{above}\n{opening}"),
            }
        },
    );
    sections.collect()
}

/// By what the notes of a project are worked out: the rules of this file, and what the project says of its
/// documents.
pub(crate) fn rules_of(settings: &KnowledgeSettings) -> Digest {
    let told = format!("{RULES} {:?} {:?}", settings.roles, settings.superseded);
    Sha256::digest(told).into()
}

/// How much what is found in a note counts. What was done once says less of how things are, and what was
/// decided otherwise since says least.
pub(crate) fn weight(read: &NoteAt<'_>, settings: &KnowledgeSettings) -> f64 {
    let of_role = match read.role(settings) {
        DocumentRole::Living | DocumentRole::Decision => 1.0,
        DocumentRole::Journal => 0.9,
    };
    if read.is_superseded(settings) {
        of_role * 0.5
    } else {
        of_role
    }
}

/// By which a search is narrowed to a role.
pub(crate) const fn label(role: DocumentRole) -> &'static str {
    match role {
        DocumentRole::Living => "living",
        DocumentRole::Decision => "decision",
        DocumentRole::Journal => "journal",
    }
}

#[cfg(test)]
mod tests {
    use yw_app::use_cases::NoteAt;
    use yw_domain::document::DocumentPath;

    use super::{cut, indexed};

    #[test]
    fn a_section_ends_where_the_next_heading_begins() {
        let text = "---\ntags: a\n---\nAbove.\n\n# One\n\nFirst.\n\n## Two\n\n# Three\n\nThird.\n";
        let path = DocumentPath::parse("Notes/Name.md").unwrap();
        let read = NoteAt::read(text, &path);
        let cuts = cut(text, &read);
        let said: Vec<(String, &str)> = cuts
            .iter()
            .map(|cut| (cut.headings.join("/"), cut.says))
            .collect();
        assert_eq!(
            said,
            [
                (String::new(), "---\ntags: a\n---\nAbove."),
                ("One".to_owned(), "First."),
                ("One/Two".to_owned(), ""),
                ("Three".to_owned(), "Third."),
            ]
        );
        let whole: String = cuts.iter().map(|cut| &text[cut.place.clone()]).collect();
        assert_eq!(whole, text);
        assert_eq!(indexed(text, &read, &path)[2].words, "Name > One > Two\n");
    }

    #[test]
    fn what_stands_above_the_headings_is_a_section_when_it_says_something() {
        let path = DocumentPath::parse("Name.md").unwrap();
        let count = |text: &str| cut(text, &NoteAt::read(text, &path)).len();
        assert_eq!(count("\n# One\n"), 1);
        assert_eq!(count("a\n# One\n"), 2);
        assert_eq!(count(""), 1);
    }
}
