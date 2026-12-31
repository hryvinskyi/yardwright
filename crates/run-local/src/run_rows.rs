//! The lists of the table of runs changed row by row, for a form of the browser. A row keeps what is
//! written beside it, wherever in its list it goes, and a list keeps the way in which it is written.
//!
//! What goes is first left as it is, and cut out of the text at the end: so every comment that does not
//! go with it stands where it stood, whatever comes after it.

mod lists;
mod names;

use std::collections::BTreeMap;
use std::mem;

use toml_edit::{
    Array, ArrayOfTables, Document, DocumentMut, InlineTable, Item, Key, RawString, Table, Value,
};

use yw_domain::run::commands::WantedRow;
use yw_settings_text::{Cut, Place, part_above, without};

use lists::{arrange, join, places};
pub(crate) use names::{NamedText, put_names};

/// How far in a new row stands where none shows it.
const INDENT: &str = "    ";

/// Something that is to go, by the way to it from the table of runs.
#[derive(Debug, Clone)]
pub(crate) struct Gone(Vec<Step>);

/// A step from a table or a list to what is in it.
#[derive(Debug, Clone)]
enum Step {
    /// What stands under this key.
    Key(String),
    /// The row at this place.
    Row(usize),
}

impl Gone {
    /// What stands under `key` in the table of runs.
    pub(crate) fn key(key: &str) -> Self {
        Self(vec![Step::Key(key.to_owned())])
    }

    /// What stands under `key` in this.
    pub(crate) fn then(mut self, key: &str) -> Self {
        self.0.push(Step::Key(key.to_owned()));
        self
    }

    /// The row at this place of this.
    pub(crate) fn row(mut self, at: usize) -> Self {
        self.0.push(Step::Row(at));
        self
    }
}

/// Takes what is `gone` out of the `document` with what is written about it. A list between brackets has
/// to be empty by then.
pub(crate) fn take_out(document: &mut DocumentMut, gone: &[Gone]) -> Option<()> {
    if !gone.is_empty() {
        let text = document.to_string();
        let cuts = {
            let document = Document::parse(text.as_str()).ok()?;
            let run = document.as_table().get("run")?;
            let cuts = gone.iter().map(|gone| cuts_of(&text, run, gone));
            cuts.collect::<Option<Vec<_>>>()?
        };
        let cuts = cuts.into_iter().flatten().collect();
        *document = without(text, cuts)?.parse().ok()?;
    }
    Some(())
}

/// Where what is `gone` from the table `run` stands in the `text`.
fn cuts_of(text: &str, run: &Item, gone: &Gone) -> Option<Vec<Cut>> {
    let (what, way) = gone.0.split_last()?;
    let within = way.iter().try_fold(run, |item, step| match step {
        Step::Key(key) => item.get(key),
        Step::Row(at) => item.get(at),
    })?;
    match what {
        Step::Key(key) => cuts_of_key(text, within, key),
        Step::Row(at) => cuts_of_table(text, within.as_array_of_tables()?.get(*at)?),
    }
}

/// Those of the `key` of a `table` with all that is under it.
fn cuts_of_key(text: &str, table: &Item, key: &str) -> Option<Vec<Cut>> {
    let item = table.get(key)?;
    match item {
        Item::None => None,
        Item::Value(Value::Array(list)) => {
            let list = list.span()?;
            let within = text.get(list.start + 1..list.end - 1)?;
            // What is on the line of the first bracket is about the whole list. The rows are gone, so the
            // comments on lines of their own are about none of them.
            let (_, lines) = within.split_once('\n').unwrap_or_default();
            let lines = lines
                .trim()
                .lines()
                .map(|line| line.trim().to_owned() + "\n");
            Some(vec![
                Cut::of_key(text, table, key)?.leaving(lines.collect()),
            ])
        }
        Item::Value(_) => Some(vec![Cut::of_key(text, table, key)?]),
        // It is written nowhere but in the keys under it.
        Item::Table(inner) if inner.is_dotted() => {
            let cuts = inner.iter().map(|(key, _)| cuts_of_key(text, item, key));
            Some(
                cuts.collect::<Option<Vec<_>>>()?
                    .into_iter()
                    .flatten()
                    .collect(),
            )
        }
        Item::Table(inner) => cuts_of_table(text, inner),
        Item::ArrayOfTables(rows) => {
            let cuts = rows.iter().map(|row| cuts_of_table(text, row));
            Some(
                cuts.collect::<Option<Vec<_>>>()?
                    .into_iter()
                    .flatten()
                    .collect(),
            )
        }
    }
}

/// Those of a `table` that has a header, and of the ones under it, each of which can stand elsewhere.
fn cuts_of_table(text: &str, table: &Table) -> Option<Vec<Cut>> {
    let header = table.span()?;
    let values = table.get_values();
    let ends = values
        .iter()
        .filter_map(|(_, value)| Some(value.span()?.end));
    let end = ends.fold(header.end, usize::max);
    let mut cuts = vec![Cut::of(text, header.start..end, table.decor().prefix())?];
    for (_, item) in table.iter() {
        match item {
            Item::Table(inner) if !inner.is_dotted() => cuts.extend(cuts_of_table(text, inner)?),
            Item::ArrayOfTables(rows) => {
                for row in rows {
                    cuts.extend(cuts_of_table(text, row)?);
                }
            }
            Item::Table(_) | Item::Value(_) | Item::None => {}
        }
    }
    Some(cuts)
}

/// Has the list `key` of a `table` hold these texts.
pub(crate) fn put_texts(
    table: &mut Place<'_>,
    key: &str,
    rows: &[WantedRow<String>],
) -> Option<()> {
    let Some(list) = table.item(key) else {
        table.set(
            key,
            rows.iter().map(|row| row.is.as_str()).collect::<Array>(),
        );
        return Some(());
    };
    let new = |row: &WantedRow<String>| (row.was, Value::from(row.is.as_str()));
    let placed = rows.iter().map(new).collect();
    arrange(list.as_array_mut()?, placed, |at, value| {
        let says = rows.get(at)?.is.as_str();
        if value.as_str() != Some(says) {
            *value = Value::from(says);
        }
        Some(())
    })
}

/// Has the list `key` of the table `run` hold these rows, and gives the places of the tables that are left
/// in it and are to go. `say` has the table of a row say what it is to; it gets the place at which that
/// table stands in the list.
pub(crate) fn put_rows<T>(
    run: &mut Place<'_>,
    key: &str,
    rows: &[WantedRow<T>],
    mut say: impl FnMut(usize, Place<'_>, &T) -> Option<()>,
) -> Option<Vec<usize>> {
    if run.item(key).is_none() {
        if rows.is_empty() {
            return Some(Vec::new());
        }
        let empty = match run {
            Place::Table(_) => Item::ArrayOfTables(ArrayOfTables::new()),
            Place::Inline(_) => Item::Value(Value::Array(Array::new())),
        };
        run.put(&Key::new(key), empty);
    }
    let list = run.item(key)?;
    if let Some(tables) = list.as_array_of_tables_mut() {
        return put_tables(tables, rows, say);
    }
    let new = |row: &WantedRow<T>| (row.was, Value::InlineTable(InlineTable::new()));
    let placed = rows.iter().map(new).collect();
    arrange(list.as_array_mut()?, placed, |at, value| {
        let table = Place::Inline(value.as_inline_table_mut()?);
        say(at, table, &rows.get(at)?.is)
    })?;
    Some(Vec::new())
}

/// Has the list hold these rows, each in a table under a header of its own, and gives the places of the
/// tables that are to go. A row stands where the file had one: other tables can stand between them, and so
/// can comments that are about none of them.
fn put_tables<T>(
    list: &mut ArrayOfTables,
    rows: &[WantedRow<T>],
    mut say: impl FnMut(usize, Place<'_>, &T) -> Option<()>,
) -> Option<Vec<usize>> {
    let mut had: Vec<Option<Table>> = mem::take(list).into_iter().map(Some).collect();
    let stood: Vec<_> = had.iter().flatten().map(Table::position).collect();
    let was: Vec<_> = rows.iter().map(|row| row.was).collect();
    let places = places(&was);
    let heads: Vec<_> = places
        .iter()
        .map(|place| take_head(had.get_mut(*place)?.as_mut()?))
        .collect();
    let mut tables = BTreeMap::new();
    for ((row, place), head) in rows.iter().zip(places).zip(heads) {
        let mut table = match row.was {
            Some(was) => had.get_mut(was)?.take()?,
            None => Table::new(),
        };
        table.set_position(stood.get(place).or(stood.last()).copied().flatten());
        if let Some(head) = head {
            let above = join(&head, above(&table).unwrap_or_default());
            table.decor_mut().set_prefix(above);
        }
        say(place, Place::Table(&mut table), &row.is)?;
        tables.insert(place, table);
    }
    let mut gone = Vec::new();
    for (at, table) in had.into_iter().enumerate() {
        // A new row can stand where one goes.
        if let Some(table) = table
            && !tables.contains_key(&at)
        {
            tables.insert(at, table);
            gone.push(at);
        }
    }
    for table in tables.values_mut() {
        has_its_own_below(table);
    }
    list.extend(tables.into_values());
    Some(gone)
}

/// Has the tables under that of a row stand right below it. A header names the last row that stands above
/// it, so one that stayed in its place would be about another row.
fn has_its_own_below(table: &mut Table) {
    for (_, item) in table.iter_mut() {
        if let Item::Table(inner) = item {
            inner.set_position(None);
            has_its_own_below(inner);
        }
    }
}

/// What is written above the header of `table`; `None` for a new one.
fn above(table: &Table) -> Option<&str> {
    table.decor().prefix()?.as_str()
}

/// Takes the comments from above the `table` that are not about it.
fn take_head(table: &mut Table) -> Option<String> {
    let (head, own) = part_above(above(table)?);
    let (head, own) = (head.to_owned(), own.to_owned());
    head.contains('#').then(|| {
        table.decor_mut().set_prefix(own);
        head
    })
}

/// What is written in the place that `raw` is of.
fn text(raw: Option<&RawString>) -> String {
    let text = raw.and_then(RawString::as_str);
    text.unwrap_or_default().to_owned()
}
