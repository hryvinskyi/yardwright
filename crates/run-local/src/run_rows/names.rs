//! A table that gives names a text each, changed name by name. A name that is given another one keeps its
//! place and what is written beside it.

use toml_edit::{InlineTable, Key, Value};

use yw_settings_text::Place;

use super::{INDENT, text};

/// A name with its text, as it is to stand in a table.
pub(crate) struct NamedText<'a> {
    /// What the name was; `None` for a new one.
    pub(crate) was: Option<&'a str>,
    pub(crate) name: &'a str,
    pub(crate) text: &'a str,
}

/// Has the table `key` of a `parent` give these names their texts. A name that is to go is not in it any
/// more by then.
pub(crate) fn put_names(parent: &mut Place<'_>, key: &str, names: &[NamedText<'_>]) -> Option<()> {
    if parent.item(key).is_none() {
        parent.set(key, InlineTable::new());
    }
    let mut table = parent.at(key)?;
    let renamed = |had: &str| {
        let mut names = names.iter();
        let name = names.find(|name| name.was == Some(had));
        name.map_or(had, |name| name.name).to_owned()
    };
    let had = table.keys();
    if had.iter().any(|name| renamed(name) != *name) {
        // Two can have changed their names with each other.
        let taken: Vec<_> = had.iter().filter_map(|name| table.take(name)).collect();
        for (key, item) in taken {
            let mut new = Key::new(renamed(key.get()));
            *new.leaf_decor_mut() = key.leaf_decor().clone();
            *new.dotted_decor_mut() = key.dotted_decor().clone();
            table.put(&new, item);
        }
    }
    for name in names {
        match table.item(name.name) {
            Some(item) if item.as_str() == Some(name.text) => {}
            Some(_) => table.set(name.name, name.text),
            None => match &mut table {
                Place::Table(_) => table.set(name.name, name.text),
                Place::Inline(inline) => append(inline, name)?,
            },
        }
    }
    Some(())
}

/// Puts a new name after all that the `table` between braces has, in the way in which the last one of them
/// is written. The comment beside that one stays beside it.
fn append(table: &mut InlineTable, name: &NamedText<'_>) -> Option<()> {
    let mut key = Key::new(name.name);
    let mut value = Value::from(name.text);
    let last = table.iter().last().map(|(key, _)| key.to_owned());
    let Some(last) = last else {
        if !text(Some(table.trailing())).contains('#') {
            table.set_trailing("");
        }
        table.insert_formatted(&key, value);
        return Some(());
    };
    let prefix = text(table.key(&last)?.leaf_decor().prefix());
    let indent = prefix.rsplit_once('\n').map(|(_, indent)| indent);
    let above = table.get_mut(&last)?.decor_mut();
    let mut after = text(above.suffix());
    above.set_suffix("");
    if table.trailing_comma() {
        after.push_str(&text(Some(table.trailing())));
    }
    let (beside, end) = match after.rsplit_once('\n') {
        Some((beside, end)) => (Some(beside), format!("\n{end}")),
        None => (None, after.clone()),
    };
    if beside.is_some() || indent.is_some() {
        let (beside, indent) = (beside.unwrap_or_default(), indent.unwrap_or(INDENT));
        key.leaf_decor_mut()
            .set_prefix(format!("{beside}\n{indent}"));
    }
    if table.trailing_comma() {
        value.decor_mut().set_suffix("");
        table.set_trailing(end);
    } else {
        value.decor_mut().set_suffix(end);
    }
    value.decor_mut().set_prefix(" ");
    table.insert_formatted(&key, value);
    Some(())
}
