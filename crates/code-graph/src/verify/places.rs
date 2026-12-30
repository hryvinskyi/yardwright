//! What stands at a place that a program outside names, if the graph has anything exactly there.

use std::collections::BTreeMap;
use std::rc::Rc;

use yw_code_engine::EngineError;
use yw_code_model::adapter::{StatedLocation, StatedPlace};
use yw_code_model::answer::Location;
use yw_code_model::digest::Digest;
use yw_code_model::facts::{DeclarationKind, FileFacts, LocalId, Target};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{AdapterId, RelativePath};
use yw_code_model::place::{Lines, Site, Span};
use yw_code_model::publication::FactsEnd;
use yw_code_model::reader::{FileRow, GraphReader};
use yw_code_store::Reader;

use crate::error::Result;
use crate::local::part;
use crate::ports::{Program, Sees};
use crate::programs::OTHER_VERSION;
use crate::source::Files;

/// One end of a pair, as the store keeps it.
pub(super) type End = FactsEnd;

/// A reference of the graph.
pub(super) struct Reference {
    pub(super) site: Site,
    pub(super) end: End,
}

/// Why a place that a program names is not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Why {
    /// It is about another text of the file, or does not say of which one.
    OtherVersion,
    /// The view has no such file.
    Outside,
    /// The graph has nothing exactly there.
    Nowhere,
}

/// How many places of one program were not taken.
#[derive(Debug, Default)]
pub(super) struct Dropped {
    pub(super) other_version: usize,
    outside: usize,
    nowhere: usize,
}

impl Dropped {
    pub(super) fn count(&mut self, why: Why) {
        let one = match why {
            Why::OtherVersion => &mut self.other_version,
            Why::Outside => &mut self.outside,
            Why::Nowhere => &mut self.nowhere,
        };
        *one += 1;
    }

    pub(super) fn gaps(&self, id: &AdapterId) -> impl Iterator<Item = Gap> {
        let told = [
            (self.other_version, OTHER_VERSION),
            (
                self.outside,
                "named a file that is not among those asked about",
            ),
            (
                self.nowhere,
                "named a place where the graph has nothing of that kind",
            ),
        ];
        let told = told.into_iter().filter(|(times, _)| *times > 0);
        told.map(move |(times, what)| Gap {
            detail: Some(match times {
                1 => format!("{id}: {what}"),
                many => format!("{id}: {what}, {many} times"),
            }),
            ..Gap::new(GapReason::AdapterFailed)
        })
    }
}

/// The texts of a view, each read once.
pub(super) struct Texts<'a, 'g> {
    files: &'a Files<'g>,
    known: BTreeMap<RelativePath, Option<Rc<str>>>,
}

impl<'a, 'g> Texts<'a, 'g> {
    pub(super) const fn of(files: &'a Files<'g>) -> Self {
        Self {
            files,
            known: BTreeMap::new(),
        }
    }

    /// The text of a file with this digest; none when the file is of another one or no UTF-8.
    ///
    /// # Errors
    /// [`Error::Moved`](crate::error::Error::Moved) when the file changed since the view was listed.
    pub(super) fn get(&mut self, path: &RelativePath, content: Digest) -> Result<Option<Rc<str>>> {
        if let Some(known) = self.known.get(path) {
            return Ok(known.clone());
        }
        let bytes = self.files.text(path)?;
        let text = (Digest::of(&bytes) == content).then_some(bytes);
        let text = text.and_then(|bytes| String::from_utf8(bytes).ok());
        let text: Option<Rc<str>> = text.map(Rc::from);
        self.known.insert(path.clone(), text.clone());
        Ok(text)
    }

    /// The file and the offset that a program names.
    fn find(
        &mut self,
        reader: &Reader,
        program: &Program,
        stated: &StatedLocation,
    ) -> Result<std::result::Result<(FileRow, Span), Why>> {
        let Ok(path) = RelativePath::parse(&stated.path) else {
            return Ok(Err(Why::Outside));
        };
        let Some(row) = reader.file(&path).map_err(EngineError::from)? else {
            return Ok(Err(Why::Outside));
        };
        let is_of_this_text = match (stated.digest, program.sees) {
            (Some(digest), _) => digest == row.file.content,
            // The host asked it with the files that are on the disk, and these are the same.
            (None, Sees::TheDisk) => true,
            (None, Sees::TheView) => false,
        };
        let Some(text) = self
            .get(&path, row.file.content)?
            .filter(|_| is_of_this_text)
        else {
            return Ok(Err(Why::OtherVersion));
        };
        let span = Lines::of(text.as_bytes())
            .ok()
            .and_then(|lines| span(&lines, stated.at));
        Ok(span.map(|span| (row, span)).ok_or(Why::Nowhere))
    }

    /// The declaration whose name stands at a place. One that shares the place with another is none.
    pub(super) fn declaration(
        &mut self,
        reader: &Reader,
        program: &Program,
        stated: &StatedLocation,
    ) -> Result<std::result::Result<End, Why>> {
        let (row, at) = match self.find(reader, program, stated)? {
            Ok(found) => found,
            Err(why) => return Ok(Err(why)),
        };
        let Some(facts) = reader.facts(row.file.id).map_err(EngineError::from)? else {
            return Ok(Err(Why::Nowhere));
        };
        let named = names(&facts).filter(|(_, site)| site.span.contains(at.start));
        let named: Vec<_> = named.collect();
        let least = named.iter().map(|(_, site)| site.span.len()).min();
        let mut named = named
            .into_iter()
            .filter(|(_, site)| Some(site.span.len()) == least);
        Ok(match (named.next(), named.next()) {
            (Some((local, _)), None) => Ok(end(&row, local)),
            _ => Err(Why::Nowhere),
        })
    }

    /// The declaration whose name is exactly these bytes of a file.
    pub(super) fn declared(
        &self,
        reader: &Reader,
        path: &RelativePath,
        site: Site,
    ) -> Result<Option<End>> {
        let Some(row) = reader.file(path).map_err(EngineError::from)? else {
            return Ok(None);
        };
        let facts = reader.facts(row.file.id).map_err(EngineError::from)?;
        Ok(facts.and_then(|facts| {
            let mut named = names(&facts).filter(|(_, own)| *own == site);
            match (named.next(), named.next()) {
                (Some((local, _)), None) => Some(end(&row, local)),
                _ => None,
            }
        }))
    }

    /// The references that stand at a place, all of them of the same bytes.
    pub(super) fn references(
        &mut self,
        reader: &Reader,
        program: &Program,
        stated: &StatedLocation,
    ) -> Result<std::result::Result<(FileRow, Vec<Reference>), Why>> {
        let (row, at) = match self.find(reader, program, stated)? {
            Ok(found) => found,
            Err(why) => return Ok(Err(why)),
        };
        let Some(facts) = reader.facts(row.file.id).map_err(EngineError::from)? else {
            return Ok(Err(Why::Nowhere));
        };
        let sites = facts.references.iter().map(|one| one.site);
        let there = sites.filter(|site| site.span.contains(at.start));
        let Some(site) = there.min_by_key(|site| site.span.len()) else {
            return Ok(Err(Why::Nowhere));
        };
        let references = of_site(&row, &facts, site);
        Ok(Ok((row, references)))
    }

    /// The references whose bytes are exactly these. A member that the text only implies, as the one that
    /// a call of a value uses, is left out: a program answers for the name that stands there or beside it.
    ///
    /// # Errors
    /// Those of [`Texts::get`].
    pub(super) fn references_at(
        &mut self,
        reader: &Reader,
        row: &FileRow,
        site: Site,
    ) -> Result<Vec<Reference>> {
        let facts = reader.facts(row.file.id).map_err(EngineError::from)?;
        let Some(facts) = facts else {
            return Ok(Vec::new());
        };
        let mut members = facts.references.iter().filter_map(|one| match &one.target {
            Target::Member { name, .. } if one.site == site => Some(name),
            Target::Member { .. } | Target::Path(_) | Target::Dynamic => None,
        });
        let text = self.get(&row.file.path, row.file.content)?;
        let written = text.as_deref().and_then(|text| part(text, site.span));
        let is_implied = members.any(|name| !written.is_some_and(|text| names_it(text, name)));
        Ok(if is_implied {
            Vec::new()
        } else {
            of_site(row, &facts, site)
        })
    }

    /// A place that is only told, by the lines of the text.
    pub(super) fn location(
        &mut self,
        reader: &Reader,
        program: &Program,
        stated: &StatedLocation,
    ) -> Result<std::result::Result<Location, Why>> {
        let (row, span) = match self.find(reader, program, stated)? {
            Ok(found) => found,
            Err(why) => return Ok(Err(why)),
        };
        let place = row.lines.place(span.start);
        Ok(place
            .map(|place| Location {
                path: row.file.path.clone(),
                site: Site { span, place },
            })
            .ok_or(Why::Nowhere))
    }
}

/// Whether a name is written in this text, whole and with whatever signs around it.
fn names_it(text: &str, name: &str) -> bool {
    let is_sign = |letter: char| !letter.is_alphanumeric() && letter != '_';
    let is_apart = |letter: char| is_sign(letter) && letter != '$';
    let bare = |text: &str| text.trim_matches(is_sign) == name.trim_matches(is_sign);
    bare(text) || text.split(is_apart).any(bare)
}

/// The names of the declarations. That of an implementation is the name of its type, which is declared
/// somewhere else.
fn names(facts: &FileFacts) -> impl Iterator<Item = (LocalId, Site)> {
    let named = facts.declarations.iter();
    let named = named.filter(|one| one.kind != DeclarationKind::Implementation);
    named.map(|one| (one.id, one.site))
}

fn of_site(row: &FileRow, facts: &FileFacts, site: Site) -> Vec<Reference> {
    let there = facts.references.iter().filter(|one| one.site == site);
    there
        .map(|one| Reference {
            site: one.site,
            end: end(row, one.id),
        })
        .collect()
}

fn end(row: &FileRow, local: LocalId) -> End {
    FactsEnd {
        path: row.file.path.clone(),
        facts: row.facts,
        local,
    }
}

/// The bytes that a program names. By a line and a column it names one place and no end.
fn span(lines: &Lines<'_>, at: StatedPlace) -> Option<Span> {
    match at {
        StatedPlace::Bytes { span } => lines.site(span).map(|site| site.span),
        StatedPlace::LineAndColumn { place, encoding } => {
            let line = place.line.checked_sub(1)?;
            let column = place.column.checked_sub(1)?;
            let start = lines.offset_in(line, column, encoding)?;
            Some(Span { start, end: start })
        }
    }
}
