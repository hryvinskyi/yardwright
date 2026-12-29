//! The text of the run settings as the forms of the browser change it: one table at a time, with the
//! lines ended as they were, and with everything else in it the same afterwards.

use serde::Serialize;
use sha2::{Digest as _, Sha256};
use thiserror::Error;
use toml_edit::{DocumentMut, InlineTable, Item, Key, Table, Value};

use yw_domain::run::setup::FieldRefused;

/// Why the run settings were not changed; `F` says why a field of the form cannot be so.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ChangeRefused<F = FieldRefused> {
    /// They are no longer those the person was shown.
    #[error("the run settings are no longer those that were shown")]
    Changed,
    /// This field cannot be so.
    #[error(transparent)]
    Field(#[from] F),
    /// The editor writes every line with one kind of end.
    #[error(
        "run.toml ends some of its lines as on Windows and others not: give them all the same end"
    )]
    LineEnds,
    /// The file is written in a way in which the change would reach what is not to be changed.
    #[error("run.toml is written in a way that yw cannot change without touching the rest of it")]
    Unsafe,
}

/// The `text` as `edit` leaves it, which gives nothing where it finds no table of runs.
///
/// # Errors
/// [`ChangeRefused::LineEnds`] when it has to be changed and its lines end in two ways, as the editor
/// ends every line that it writes in one, and [`ChangeRefused::Unsafe`] when it holds no table of runs.
pub(crate) fn edited<F>(
    text: &str,
    edit: impl FnOnce(&mut DocumentMut) -> Option<()>,
) -> Result<String, ChangeRefused<F>> {
    let plain = text.replace("\r\n", "\n");
    let Ok(mut document) = plain.parse::<DocumentMut>() else {
        return Err(ChangeRefused::Unsafe);
    };
    // The editor ends the last line too, also where the person did not.
    let as_it_was = document.to_string();
    if edit(&mut document).is_none() {
        return Err(ChangeRefused::Unsafe);
    }
    let edited = document.to_string();
    if edited == as_it_was {
        return Ok(text.to_owned());
    }
    let ends_as_on_windows = text.contains("\r\n");
    if ends_as_on_windows && text.replace("\r\n", "").contains('\n') {
        return Err(ChangeRefused::LineEnds);
    }
    Ok(if ends_as_on_windows {
        edited.replace('\n', "\r\n")
    } else {
        edited
    })
}

/// A table of the file, whichever way it is written.
pub(crate) enum Place<'a> {
    /// Under a header of its own, or as the first part of dotted keys.
    Table(&'a mut Table),
    /// Between braces.
    Inline(&'a mut InlineTable),
}

impl<'a> Place<'a> {
    pub(crate) fn of(item: &'a mut Item) -> Option<Self> {
        match item {
            Item::Table(table) => Some(Self::Table(table)),
            Item::Value(Value::InlineTable(table)) => Some(Self::Inline(table)),
            _ => None,
        }
    }

    pub(crate) fn item(&mut self, key: &str) -> Option<&mut Item> {
        match self {
            Self::Table(table) => table.get_mut(key),
            Self::Inline(table) => toml_edit::TableLike::get_mut(*table, key),
        }
    }

    /// The table `key` of this one.
    pub(crate) fn at(&mut self, key: &str) -> Option<Place<'_>> {
        self.item(key).and_then(Place::of)
    }

    /// The table `key` of this one, which is made when there is none.
    pub(crate) fn or_new(&mut self, key: &str) -> Option<Place<'_>> {
        if self.item(key).is_none() {
            let new = self.empty();
            self.put(&Key::new(key), new);
        }
        self.at(key)
    }

    /// An empty table that can stand in this one.
    pub(crate) fn empty(&self) -> Item {
        match self {
            Self::Table(table) if !table.is_dotted() => Item::Table(Table::new()),
            Self::Table(_) | Self::Inline(_) => Item::Value(Value::InlineTable(InlineTable::new())),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        match self {
            Self::Table(table) => table.is_empty(),
            Self::Inline(table) => table.is_empty(),
        }
    }

    pub(crate) fn keys(&self) -> Vec<String> {
        match self {
            Self::Table(table) => table.iter().map(|(key, _)| key.to_owned()).collect(),
            Self::Inline(table) => table.iter().map(|(key, _)| key.to_owned()).collect(),
        }
    }

    /// Puts `item` under `key`, which it did not have.
    pub(crate) fn put(&mut self, key: &Key, item: Item) {
        match self {
            Self::Table(table) => {
                table.insert_formatted(key, item);
            }
            Self::Inline(table) => {
                if let Ok(value) = item.into_value() {
                    table.insert_formatted(key, value);
                }
            }
        }
    }

    pub(crate) fn take(&mut self, key: &str) -> Option<(Key, Item)> {
        match self {
            Self::Table(table) => table.remove_entry(key),
            Self::Inline(table) => {
                let (key, value) = table.remove_entry(key)?;
                Some((key, Item::Value(value)))
            }
        }
    }

    /// Gives `key` this value. What is written beside the one it had stays there.
    pub(crate) fn set(&mut self, key: &str, value: impl Into<Value>) {
        let mut value = value.into();
        if let Some(had) = self.item(key).and_then(Item::as_value_mut) {
            *value.decor_mut() = had.decor().clone();
            *had = value;
        } else {
            self.put(&Key::new(key), Item::Value(value));
        }
    }

    pub(crate) fn set_or_take(&mut self, key: &str, value: Option<&str>) {
        match value {
            Some(value) => self.set(key, value),
            None => {
                self.take(key);
            }
        }
    }
}

/// What a form changes in a table.
pub(crate) struct Changed<'a> {
    /// The keys whose values it changes.
    pub(crate) keys: &'a [&'a str],
    /// The keys it changes in the tables under others.
    pub(crate) within: &'a [(&'a str, &'a [&'a str])],
}

impl Changed<'_> {
    /// What `table` says beside it. A table of which nothing else is left says no more than none.
    pub(crate) fn rest_of(&self, mut table: toml::Table) -> toml::Table {
        for key in self.keys {
            table.remove(*key);
        }
        for (key, changed) in self.within {
            let Some(inner) = table.get_mut(*key).and_then(toml::Value::as_table_mut) else {
                continue;
            };
            for key in *changed {
                inner.remove(*key);
            }
            if inner.is_empty() {
                table.remove(*key);
            }
        }
        table
    }
}

/// What a text of run settings says.
#[derive(PartialEq)]
pub(crate) struct Tables {
    /// The table of runs.
    pub(crate) run: toml::Table,
    /// The other tables.
    beside: toml::Table,
}

impl Tables {
    /// What `text` says, when it holds a table of runs.
    pub(crate) fn of(text: &str) -> Option<Self> {
        let mut beside: toml::Table = text.parse().ok()?;
        let toml::Value::Table(run) = beside.remove("run")? else {
            return None;
        };
        Some(Self { run, beside })
    }

    /// The same without what a form changes in the table of runs.
    pub(crate) fn without(self, changed: &Changed<'_>) -> Self {
        Self {
            run: changed.rest_of(self.run),
            beside: self.beside,
        }
    }
}

/// The SHA-256 of what `says` holds, in lowercase hexadecimal digits.
pub(crate) fn sha256_of(says: &impl Serialize) -> Result<String, serde_json::Error> {
    let digest = Sha256::digest(serde_json::to_vec(says)?);
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}
