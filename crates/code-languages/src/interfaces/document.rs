//! A document that describes an interface, and the ways inside it.

use std::ops::Range;

use yw_code_model::digest::Digest;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::RelativePath;
use yw_code_model::place::{Place, Site, Span};

use super::tree::{NodeId, Tree};
use super::{json, yaml};
use crate::file_text::{FileText, Largest};
use crate::parts::limits::MOST_DOCUMENT_BYTES;

/// The key of a table that stands for another place.
pub(super) const REFERENCE: &str = "$ref";

/// How many references may lead from one to the next.
const MOST_STEPS: usize = 16;

const BYTE_ORDER_MARK: char = '\u{feff}';

/// A document that could be parsed.
pub(super) struct Document<'f> {
    text: FileText<'f>,
    /// Where the text begins that the tree is of.
    start: usize,
    tree: Tree<'f>,
}

/// Where a reference leads.
pub(super) struct Followed<'d> {
    pub node: NodeId,
    /// The name that the part has there, when a reference was followed to it.
    pub name: Option<&'d str>,
}

/// Why a reference leads to no part of the document.
pub(super) enum Loose {
    /// It is of another file or address.
    Outside,
    /// The document has nothing there.
    Nowhere(String),
}

impl<'f> Document<'f> {
    /// Parses a document.
    ///
    /// # Errors
    /// The [`Gap`] that it leaves when it is no text, breaks the rules of its format or is over a
    /// limit.
    pub(super) fn read(path: &'f RelativePath, bytes: &'f [u8]) -> Result<Self, Gap> {
        let largest = Largest {
            bytes: MOST_DOCUMENT_BYTES,
            rule: "a document of an interface is read up to a size of 16 MiB",
        };
        let text = FileText::read(path, bytes, largest)?;
        let all = text.all();
        let own = all.strip_prefix(BYTE_ORDER_MARK).unwrap_or(all);
        let start = all.len() - own.len();
        let is_json = path.file_name().to_ascii_lowercase().ends_with(".json");
        let tree = if is_json {
            json::read(own)
        } else {
            yaml::read(own)
        };
        let tree = tree.map_err(|error| {
            let at = start + error.at.start..start + error.at.end;
            text.gap(error.reason, Some(at), &error.detail)
        })?;
        Ok(Self { text, start, tree })
    }

    pub(super) const fn path(&self) -> &'f RelativePath {
        self.text.path()
    }

    pub(super) const fn tree(&self) -> &Tree<'f> {
        &self.tree
    }

    pub(super) fn digest(&self) -> Digest {
        Digest::of(self.text.all().as_bytes())
    }

    /// The place of a part, which the tree tells by where its own text begins.
    pub(super) fn site(&self, at: &Range<usize>) -> Site {
        let own = self.start + at.start..self.start + at.end;
        self.text.site(own).unwrap_or(Site {
            span: Span::default(),
            place: Place { line: 1, column: 1 },
        })
    }

    pub(super) fn gap(&self, reason: GapReason, at: Option<&Range<usize>>, detail: &str) -> Gap {
        let mut gap = self.text.gap(reason, None, detail);
        gap.site = at.map(|at| self.site(at));
        gap
    }

    /// Goes from a part that only refers to another one to that one, and on from there.
    ///
    /// # Errors
    /// [`Loose`] when the way leads out of the document, to nothing or in a circle.
    pub(super) fn follow(&self, node: NodeId) -> Result<Followed<'_>, Loose> {
        let mut found = Followed { node, name: None };
        for _ in 0..MOST_STEPS {
            let Some(target) = self.tree.text_of(found.node, REFERENCE) else {
                return Ok(found);
            };
            if !is_inside(target) {
                return Err(Loose::Outside);
            }
            let nowhere = || Loose::Nowhere(target.to_owned());
            found = self.part_at(target).ok_or_else(nowhere)?;
        }
        Err(Loose::Nowhere(
            "a reference that leads back to itself".to_owned(),
        ))
    }

    /// The part that a reference inside the document names, such as `#/components/schemas/Widget`.
    pub(super) fn part_at(&self, reference: &str) -> Option<Followed<'_>> {
        let mut found = Followed {
            node: self.tree.root(),
            name: None,
        };
        let way = decoded(reference.strip_prefix('#')?)?;
        if way.is_empty() {
            return Some(found);
        }
        for step in way.strip_prefix('/')?.split('/') {
            let step = step.replace("~1", "/").replace("~0", "~");
            found = match self.tree.table(found.node) {
                Some(table) => {
                    let (name, entry) = table.get_key_value(step.as_str())?;
                    Followed {
                        node: entry.value,
                        name: Some(name.as_ref()),
                    }
                }
                None => {
                    let place: usize = step.parse().ok()?;
                    Followed {
                        node: *self.tree.list(found.node)?.get(place)?,
                        name: None,
                    }
                }
            };
        }
        Some(found)
    }
}

/// Whether a reference leads to a part of the document that it stands in.
pub(super) fn is_inside(reference: &str) -> bool {
    reference.starts_with('#')
}

/// A text of an address without its `%` signs; none when it is broken.
fn decoded(text: &str) -> Option<String> {
    let mut parts = text.split('%');
    let mut bytes = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let (code, rest) = part.split_at_checked(2)?;
        bytes.push(u8::from_str_radix(code, 16).ok()?);
        bytes.extend_from_slice(rest.as_bytes());
    }
    String::from_utf8(bytes).ok()
}
