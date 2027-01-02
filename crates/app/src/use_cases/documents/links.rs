//! The links in the text of a document, and what they have to say once documents have moved.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use yw_domain::document::{Directory, DocumentPath, Leads, LinkForm, NameKey, Retold, Target};
use yw_domain::ids::DocumentId;
use yw_notes::{Link, LinkKind, Note, Replacement, replaced};

use super::content::MARKS;

/// A path that a document has left and that a link still says, with the document.
pub(super) type LeftPath = (DocumentId, DocumentPath);

/// Where a text was written and where it is to lie, and how the documents lay then and lie now.
#[derive(Debug, Clone, Copy)]
pub(super) struct Journey<'a> {
    pub(super) before: &'a Directory,
    pub(super) now: &'a Directory,
    pub(super) was: &'a DocumentPath,
    pub(super) is: &'a DocumentPath,
}

/// What makes the links of a text lead where they led.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Relinked {
    pub(super) changes: Vec<Replacement>,
    /// The former paths that the changed links said.
    pub(super) retold: BTreeSet<LeftPath>,
    /// Those that links go on saying, as their place in the text cannot say another one.
    pub(super) left: BTreeSet<LeftPath>,
}

/// A link that leads to a document.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Leading {
    pub(super) document: DocumentId,
    target: String,
    form: LinkForm,
}

impl<'a> Journey<'a> {
    /// That of a text about which nothing tells how the documents lay when it was written.
    pub(super) const fn over(
        directory: &'a Directory,
        was: &'a DocumentPath,
        is: &'a DocumentPath,
    ) -> Self {
        Self {
            before: directory,
            now: directory,
            was,
            is,
        }
    }
}

impl Leading {
    /// Whether the link leads to its document from the one at `from`.
    pub(super) fn is_led(&self, directory: &Directory, from: &DocumentPath) -> bool {
        let target = Target {
            text: &self.target,
            form: self.form,
        };
        directory.leads(target, from) == Leads::To(self.document)
    }
}

pub(super) fn target_of(link: &Link) -> Target<'_> {
    Target {
        text: &link.target,
        form: match link.kind {
            LinkKind::Wiki | LinkKind::Property => LinkForm::Wiki,
            LinkKind::Markdown => LinkForm::Markdown,
        },
    }
}

/// The names of the documents that the links of `text` can mean in a document at one of these paths.
pub(super) fn names(text: &str, paths: &[DocumentPath]) -> BTreeSet<NameKey> {
    names_in(&Note::read(text, &MARKS), paths)
}

/// The same for a note that is read already.
pub(super) fn names_in(note: &Note, paths: &[DocumentPath]) -> BTreeSet<NameKey> {
    let targets = note.links.iter().map(target_of);
    targets
        .flat_map(|target| paths.iter().flat_map(move |path| target.names(path)))
        .collect()
}

/// What makes the links of `text` lead where they led.
pub(super) fn relinked(text: &str, journey: Journey<'_>) -> Relinked {
    let relinked = looked_through(text, journey);
    if relinked.changes.is_empty() {
        return relinked;
    }
    // Whoever looks through the documents reads this text again. If that changed it once more, it would never
    // come to an end.
    let new = replaced(text, &relinked.changes);
    let Journey { now, is, .. } = journey;
    let again = looked_through(&new, Journey::over(now, is, is));
    if again.changes.is_empty() {
        return relinked;
    }
    let mut left = relinked.left;
    left.extend(relinked.retold);
    Relinked {
        left,
        ..Relinked::default()
    }
}

fn looked_through(text: &str, journey: Journey<'_>) -> Relinked {
    let Journey {
        before,
        now,
        was,
        is,
    } = journey;
    let note = Note::read(text, &MARKS);
    let said_by = |link: &Link| -> Vec<LeftPath> {
        let places = before.left_by(target_of(link), was).into_iter();
        places
            .map(|place| (place.document, place.path.clone()))
            .collect()
    };
    let mut left = BTreeSet::new();
    let mut asked: BTreeMap<usize, Vec<LeftPath>> = BTreeMap::new();
    let retargeted = note.retargeted(text, |link| {
        match now.retold(target_of(link), before, was, is) {
            Retold::Stays => None,
            Retold::To(new) => {
                let said = asked.entry(link.target_span.start).or_default();
                said.extend(said_by(link));
                Some(new)
            }
            Retold::Unwritable => {
                left.extend(said_by(link));
                None
            }
        }
    });
    left.extend(retargeted.left.iter().flat_map(said_by));
    let changes = retargeted.changes;
    let changed = changes.iter().map(|change| change.at.start);
    let retold = changed.filter_map(|start| asked.remove(&start));
    Relinked {
        retold: retold.flatten().collect(),
        left,
        changes,
    }
}

/// The links of `text` in a document at `at` that lead to one other document each, every one of them once.
pub(super) fn leading(text: &str, directory: &Directory, at: &DocumentPath) -> Vec<Leading> {
    let links = Note::read(text, &MARKS).links;
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for link in &links {
        let target = target_of(link);
        let Leads::To(document) = directory.leads(target, at) else {
            continue;
        };
        let leading = Leading {
            document,
            target: link.target.clone(),
            form: target.form,
        };
        if seen.insert(leading.clone()) {
            found.push(leading);
        }
    }
    found
}

/// The documents to which the links of a note at `at` lead.
pub(super) fn leading_to(
    note: &Note,
    directory: &Directory,
    at: &DocumentPath,
) -> BTreeSet<DocumentId> {
    let leads = note
        .links
        .iter()
        .filter_map(|link| match directory.leads(target_of(link), at) {
            Leads::To(document) => Some(document),
            Leads::Among(_) | Leads::Nowhere => None,
        });
    leads.collect()
}

#[cfg(test)]
mod tests;
