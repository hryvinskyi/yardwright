//! Links that do not lead to what they say, found without any code.

use std::collections::BTreeSet;

use yw_domain::document::{
    Directory, DocumentKind, DocumentPath, FaultyLink, Leads, LinkAt, LinkFault, NameKey,
};
use yw_domain::ids::DocumentId;
use yw_domain::settings::KnowledgeSettings;
use yw_domain::statement::ParagraphDigest;
use yw_notes::{Fingerprint, Link, LinkKind, Note, Span};

use super::links::{names_in, target_of};
use super::looking::NoteAt;

/// How many documents that share a name are told.
const MOST_PATHS: usize = 10;

/// How much of a link is told, in characters.
const LONGEST: usize = 300;

/// The documents that some links can mean, those that were removed apart.
#[derive(Debug, Default)]
pub struct Surroundings {
    /// Those that are there, and those to which links are still being rewritten.
    pub there: Directory,
    /// Those that were removed, at the paths where they lay last.
    pub removed: Directory,
}

/// A link to a place in a document that is there. Whether the place is, its text tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceAsked {
    /// The link.
    pub at: LinkAt,
    /// The document.
    pub document: DocumentId,
    headings: Vec<String>,
    label: Option<String>,
}

/// What the links of a note come to.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct LinksLookedAt {
    /// Those that are wrong whatever the documents say.
    pub faults: Vec<FaultyLink>,
    /// Those that only the text of another document can tell.
    pub places: Vec<PlaceAsked>,
    /// The documents that took the place of the note, each with the link that says so.
    pub successors: Vec<(LinkAt, DocumentId)>,
}

impl LinksLookedAt {
    fn blame(&mut self, at: LinkAt, fault: LinkFault) {
        self.faults.push(FaultyLink { at, fault });
    }
}

impl NoteAt<'_> {
    /// Looks at the links of the note, which was read from `text`. What is struck through, and what stands in a
    /// generated region, is nobody's statement.
    pub fn looked_at_links(
        &self,
        text: &str,
        settings: &KnowledgeSettings,
        around: &Surroundings,
    ) -> LinksLookedAt {
        let note = &self.note;
        let mut looked = LinksLookedAt::default();
        let is_generated = |link: &Link| {
            let mut regions = note.regions.iter();
            regions.any(|region| region.span.holds(link.span))
        };
        let links = note.links.iter();
        for link in links.filter(|link| !link.is_struck && !is_generated(link)) {
            self.look_at(link, text, around, &mut looked);
        }
        if self.is_superseded(settings) {
            self.look_for_successor(text, settings, around, &mut looked);
        }
        looked
    }

    /// Whether the note has the place, where `asked` is a link to a place in it.
    pub fn has_place(&self, asked: &PlaceAsked) -> bool {
        self.note.has_place(&asked.headings, asked.label.as_deref())
    }

    fn look_at(&self, link: &Link, text: &str, around: &Surroundings, looked: &mut LinksLookedAt) {
        let target = target_of(link);
        let at = link_at(&self.note, link.span, text);
        match around.there.leads(target, self.path) {
            Leads::To(document) => {
                if let Some(path) = around.removed.path_of(document) {
                    let path = path.clone();
                    looked.blame(at, LinkFault::Removed { path });
                    return;
                }
                let path = around.there.path_of(document);
                let is_note = path.is_some_and(|path| match path.kind() {
                    DocumentKind::Note => true,
                    DocumentKind::File => false,
                });
                if is_note && (!link.headings.is_empty() || link.label.is_some()) {
                    looked.places.push(PlaceAsked {
                        at,
                        document,
                        headings: link.headings.clone(),
                        label: link.label.clone(),
                    });
                }
            }
            Leads::Among(documents) => {
                let paths = documents
                    .iter()
                    .filter_map(|document| around.there.path_of(*document));
                let paths: Vec<DocumentPath> = paths.take(MOST_PATHS).cloned().collect();
                let more = documents.len() - paths.len();
                looked.blame(at, LinkFault::Ambiguous { paths, more });
            }
            Leads::Nowhere if means_a_document(link, self.path) => {
                let fault = match around.removed.leads(target, self.path) {
                    Leads::To(document) => around.removed.path_of(document),
                    // Any of them was the one.
                    Leads::Among(documents) => {
                        let last = documents.last();
                        last.and_then(|document| around.removed.path_of(*document))
                    }
                    Leads::Nowhere => None,
                };
                let fault = fault.cloned();
                let fault = fault.map_or(LinkFault::NoDocument, |path| LinkFault::Removed { path });
                looked.blame(at, fault);
            }
            Leads::Nowhere => {}
        }
    }

    fn look_for_successor(
        &self,
        text: &str,
        settings: &KnowledgeSettings,
        around: &Surroundings,
        looked: &mut LinksLookedAt,
    ) {
        let front = self.note.front.as_ref();
        let mut entries = front.into_iter().flat_map(|front| &front.entries);
        let Some(said) = entries.find(|entry| entry.key == settings.superseded.field()) else {
            return;
        };
        let links = self.note.links.iter();
        let links: Vec<&Link> = links.filter(|link| said.span.holds(link.span)).collect();
        if links.is_empty() {
            let at = link_at(&self.note, said.span, text);
            looked.blame(at, LinkFault::NoSuccessor);
        }
        for link in links {
            if let Leads::To(document) = around.there.leads(target_of(link), self.path)
                && around.removed.path_of(document).is_none()
            {
                let at = link_at(&self.note, link.span, text);
                looked.successors.push((at, document));
            }
        }
    }

    /// The names of the documents that its links can mean, and its own name.
    pub fn names_around(&self) -> BTreeSet<NameKey> {
        let mut names = names_in(&self.note, std::slice::from_ref(self.path));
        names.insert(self.path.name_key());
        names
    }
}

/// The link at `span` of `text`, which the note was read from.
fn link_at(note: &Note, span: Span, text: &str) -> LinkAt {
    let paragraphs = &note.paragraphs;
    let paragraph = paragraphs.partition_point(|paragraph| paragraph.span.end < span.end);
    let paragraph = paragraphs.get(paragraph);
    let paragraph = paragraph.filter(|paragraph| paragraph.span.holds(span));
    LinkAt {
        paragraph: paragraph.and_then(|paragraph| digest_of(paragraph.fingerprint)),
        written: span.of(text).trim().chars().take(LONGEST).collect(),
        start: span.start,
    }
}

/// The digest by which the store knows a paragraph.
pub(super) fn digest_of(fingerprint: Fingerprint) -> Option<ParagraphDigest> {
    ParagraphDigest::parse(&fingerprint.to_string()).ok()
}

/// Whether a link that leads to no document was to lead to one. `[…](…)` is also how a note names code and
/// folders, and what lies above the top of the project.
fn means_a_document(link: &Link, from: &DocumentPath) -> bool {
    match link.kind {
        LinkKind::Wiki | LinkKind::Property => true,
        LinkKind::Markdown => {
            let path = link.target.to_ascii_lowercase();
            (link.is_embed || path.ends_with(".md")) && !target_of(link).leads_out(from)
        }
    }
}

#[cfg(test)]
#[path = "link_faults_tests.rs"]
mod tests;
