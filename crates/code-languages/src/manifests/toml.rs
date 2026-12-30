//! A manifest or a lock file that is written in TOML, with the places of what it says.

use std::ops::Range;

use toml::Spanned;
use toml::de::{DeString, DeTable, DeValue};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::RelativePath;
use yw_code_model::place::Site;

use crate::file_text::FileText;
use crate::manifests::text;

/// A manifest or a lock file that could be parsed.
pub(super) struct Manifest<'f> {
    text: FileText<'f>,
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
        let text = text::read(path, bytes)?;
        let table = DeTable::parse(text.all())
            .map_err(|error| text.gap(GapReason::GrammarError, error.span(), error.message()))?;
        Ok(Self { text, table })
    }

    pub(super) const fn path(&self) -> &'f RelativePath {
        self.text.path()
    }

    /// The table that the whole file is.
    pub(super) fn root(&self) -> Table<'_> {
        Table {
            entries: self.table.get_ref(),
            at: 0..0,
        }
    }

    pub(super) fn site(&self, at: Range<usize>) -> Option<Site> {
        self.text.site(at)
    }

    pub(super) fn gap(&self, reason: GapReason, at: Option<Range<usize>>, detail: &str) -> Gap {
        self.text.gap(reason, at, detail)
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
        self.get(key).map(|own| own.texts()).unwrap_or_default()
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

    pub(super) fn boolean(&self) -> Option<bool> {
        self.value.get_ref().as_bool()
    }

    /// The texts of the list that it is, with the place of each.
    pub(super) fn texts(&self) -> Vec<(&'m str, Range<usize>)> {
        let list = self.value.get_ref().as_array();
        list.into_iter()
            .flatten()
            .filter_map(|one| Some((one.get_ref().as_str()?, one.span())))
            .collect()
    }
}
