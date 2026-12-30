//! The text of one manifest, and the places of what it says.

use std::ops::Range;

use toml::Spanned;
use toml::de::{DeString, DeTable, DeValue};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Directory, RelativePath};
use yw_code_model::place::{Lines, Site, Span};

use crate::parts::limits::shortened;

/// A manifest or a lock file that could be parsed.
pub(super) struct Manifest<'f> {
    path: &'f RelativePath,
    lines: Lines<'f>,
    table: Spanned<DeTable<'f>>,
}

/// A table of a manifest.
#[derive(Debug, Clone)]
pub(super) struct Table<'m> {
    entries: &'m DeTable<'m>,
    /// Where it is named; the beginning of the file for that of the file itself.
    at: Range<usize>,
}

/// A key of a table with its value.
#[derive(Debug, Clone, Copy)]
pub(super) struct Entry<'m> {
    key: &'m Spanned<DeString<'m>>,
    value: &'m Spanned<DeValue<'m>>,
}

impl<'f> Manifest<'f> {
    /// Parses a manifest.
    ///
    /// # Errors
    /// The [`Gap`] that it leaves when it is no text or breaks the rules of its format.
    pub(super) fn read(path: &'f RelativePath, bytes: &'f [u8]) -> Result<Self, Gap> {
        let gap = |reason, site, detail: &str| Gap {
            path: Some(path.clone()),
            site,
            detail: Some(shortened(detail)),
            ..Gap::new(reason)
        };
        let lines = Lines::of(bytes)
            .map_err(|error| gap(GapReason::FileTooLarge, None, &error.to_string()))?;
        let text = std::str::from_utf8(bytes)
            .map_err(|_| gap(GapReason::GrammarError, None, "the file is not UTF-8"))?;
        let table = DeTable::parse(text).map_err(|error| {
            let site = error.span().and_then(|at| site(&lines, at));
            gap(GapReason::GrammarError, site, error.message())
        })?;
        Ok(Self { path, lines, table })
    }

    pub(super) const fn path(&self) -> &'f RelativePath {
        self.path
    }

    /// The table that the whole file is.
    pub(super) fn root(&self) -> Table<'_> {
        Table {
            entries: self.table.get_ref(),
            at: 0..0,
        }
    }

    pub(super) fn site(&self, at: Range<usize>) -> Option<Site> {
        site(&self.lines, at)
    }

    pub(super) fn gap(&self, reason: GapReason, at: Option<Range<usize>>, detail: &str) -> Gap {
        Gap {
            path: Some(self.path.clone()),
            site: at.and_then(|at| self.site(at)),
            detail: Some(shortened(detail)),
            ..Gap::new(reason)
        }
    }
}

impl<'m> Table<'m> {
    pub(super) fn span(&self) -> Range<usize> {
        self.at.clone()
    }

    pub(super) fn entries(&self) -> impl Iterator<Item = Entry<'m>> + use<'m> {
        let entries = self.entries.iter();
        entries.map(|(key, value)| Entry { key, value })
    }

    pub(super) fn get(&self, key: &str) -> Option<Entry<'m>> {
        let (key, value) = self.entries.get_key_value(key)?;
        Some(Entry { key, value })
    }

    pub(super) fn table(&self, key: &str) -> Option<Table<'m>> {
        self.get(key)?.table()
    }

    pub(super) fn text(&self, key: &str) -> Option<&'m str> {
        self.get(key)?.text()
    }

    /// The texts of a list with the place of each.
    pub(super) fn texts(&self, key: &str) -> Vec<(&'m str, Range<usize>)> {
        let list = self
            .get(key)
            .and_then(|entry| entry.value.get_ref().as_array());
        list.into_iter()
            .flatten()
            .filter_map(|one| Some((one.get_ref().as_str()?, one.span())))
            .collect()
    }

    /// The tables of a list, as `[[bin]]` writes them.
    pub(super) fn tables(&self, key: &str) -> Vec<Table<'m>> {
        let list = self
            .get(key)
            .and_then(|entry| entry.value.get_ref().as_array());
        list.into_iter()
            .flatten()
            .filter_map(|one| {
                Some(Table {
                    entries: one.get_ref().as_table()?,
                    at: one.span(),
                })
            })
            .collect()
    }
}

impl<'m> Entry<'m> {
    pub(super) fn key(&self) -> &'m str {
        self.key.get_ref()
    }

    pub(super) fn key_span(&self) -> Range<usize> {
        self.key.span()
    }

    /// Where its value stands.
    pub(super) fn span(&self) -> Range<usize> {
        self.value.span()
    }

    pub(super) fn text(&self) -> Option<&'m str> {
        self.value.get_ref().as_str()
    }

    pub(super) fn table(&self) -> Option<Table<'m>> {
        Some(Table {
            entries: self.value.get_ref().as_table()?,
            at: self.key.span(),
        })
    }

    /// Whether the workspace says what this is.
    pub(super) fn is_inherited(&self) -> bool {
        self.table()
            .and_then(|own| own.get("workspace"))
            .and_then(|own| own.value.get_ref().as_bool())
            == Some(true)
    }
}

/// The directory that a path in a manifest leads to; none when it leads out of the repository.
pub(super) fn resolved(directory: &Directory, path: &str) -> Option<Directory> {
    let own = directory.path().into_iter().flat_map(RelativePath::parts);
    let mut parts: Vec<&str> = own.collect();
    if path.starts_with('/') {
        return None;
    }
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Directory::try_from(parts.join("/")).ok()
}

/// A file in a directory.
pub(super) fn child(directory: &Directory, file_name: &str) -> Option<RelativePath> {
    resolved(directory, file_name)?.path().cloned()
}

fn site(lines: &Lines<'_>, at: Range<usize>) -> Option<Site> {
    let start = u32::try_from(at.start).ok()?;
    let end = u32::try_from(at.end).ok()?;
    lines.site(Span { start, end })
}
