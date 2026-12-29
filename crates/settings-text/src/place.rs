//! A table of a settings file that is changed in the form in which it is written.

use toml_edit::{InlineTable, Item, Key, Table, Value};

/// A table of the file, whichever way it is written.
pub enum Place<'a> {
    /// Under a header of its own, or as the first part of dotted keys.
    Table(&'a mut Table),
    /// Between braces.
    Inline(&'a mut InlineTable),
}

impl<'a> Place<'a> {
    /// The table that `item` is; `None` when it is none.
    pub fn of(item: &'a mut Item) -> Option<Self> {
        match item {
            Item::Table(table) => Some(Self::Table(table)),
            Item::Value(Value::InlineTable(table)) => Some(Self::Inline(table)),
            Item::None | Item::Value(_) | Item::ArrayOfTables(_) => None,
        }
    }

    /// What stands under `key`.
    pub fn item(&mut self, key: &str) -> Option<&mut Item> {
        match self {
            Self::Table(table) => table.get_mut(key),
            Self::Inline(table) => toml_edit::TableLike::get_mut(*table, key),
        }
    }

    /// The table `key` of this one.
    pub fn at(&mut self, key: &str) -> Option<Place<'_>> {
        self.item(key).and_then(Place::of)
    }

    /// The table `key` of this one, which is made when there is none.
    pub fn or_new(&mut self, key: &str) -> Option<Place<'_>> {
        if self.item(key).is_none() {
            let new = self.empty();
            self.put(&Key::new(key), new);
        }
        self.at(key)
    }

    /// An empty table that can stand in this one.
    pub fn empty(&self) -> Item {
        match self {
            Self::Table(table) if !table.is_dotted() => Item::Table(Table::new()),
            Self::Table(_) | Self::Inline(_) => Item::Value(Value::InlineTable(InlineTable::new())),
        }
    }

    /// Whether it says nothing.
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Table(table) => table.is_empty(),
            Self::Inline(table) => table.is_empty(),
        }
    }

    /// Its keys, in their order.
    pub fn keys(&self) -> Vec<String> {
        match self {
            Self::Table(table) => table.iter().map(|(key, _)| key.to_owned()).collect(),
            Self::Inline(table) => table.iter().map(|(key, _)| key.to_owned()).collect(),
        }
    }

    /// Puts `item` under `key`, which it did not have.
    pub fn put(&mut self, key: &Key, item: Item) {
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

    /// Takes `key` out with what is written above it.
    pub fn take(&mut self, key: &str) -> Option<(Key, Item)> {
        match self {
            Self::Table(table) => table.remove_entry(key),
            Self::Inline(table) => {
                let (key, value) = table.remove_entry(key)?;
                Some((key, Item::Value(value)))
            }
        }
    }

    /// Gives `key` this value. What is written beside the one it had stays there.
    pub fn set(&mut self, key: &str, value: impl Into<Value>) {
        let mut value = value.into();
        if let Some(had) = self.item(key).and_then(Item::as_value_mut) {
            *value.decor_mut() = had.decor().clone();
            *had = value;
        } else {
            self.put(&Key::new(key), Item::Value(value));
        }
    }

    /// Gives `key` this value, or takes it out where there is none.
    pub fn set_or_take(&mut self, key: &str, value: Option<&str>) {
        match value {
            Some(value) => self.set(key, value),
            None => {
                self.take(key);
            }
        }
    }
}
