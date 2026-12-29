//! The parts of the form changed in the table of runs. A row keeps what is written beside it, wherever
//! in its list it goes, and a list keeps the way in which it is written.
//!
//! What goes is first left as it is, and cut out of the text at the end: so every comment that does not
//! go with it stands where it stood, whatever comes after it.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::ops::Range;

use toml_edit::{
    Array, ArrayOfTables, Document, DocumentMut, InlineTable, Item, Key, RawString, Table, Value,
};

use yw_domain::run::commands::{CommandsPart, NamedCommand, WantedPart, WantedRow};

use super::lists::{arrange, join, opens_blank, part_above, places};
use crate::run_text::Place;

/// Something of the table of runs that is to go.
enum Gone {
    /// This key.
    Key(&'static str),
    /// The table at this place of the list under this key.
    Row(&'static str, usize),
}

/// Has the `document` say what is `wanted` of each part; `None` when it holds no table of runs, or a
/// part in a form that is no list. In a document whose lines end `as_on_windows`, a command of several
/// lines is written on one: the ends of those lines would become part of the command.
pub(super) fn edit(
    document: &mut DocumentMut,
    wanted: &BTreeMap<CommandsPart, WantedPart<'_>>,
    as_on_windows: bool,
) -> Option<()> {
    let mut run = Place::of(document.as_table_mut().get_mut("run")?)?;
    let mut gone = Vec::new();
    for (part, wanted) in wanted {
        let key = part.as_str();
        let rows = match wanted {
            WantedPart::Named(rows) => put_named(&mut run, key, rows, as_on_windows)?,
            WantedPart::Texts(rows) => {
                put_texts(&mut run, key, rows)?;
                Vec::new()
            }
        };
        gone.extend(rows.into_iter().map(|at| Gone::Row(key, at)));
        let is_in_brackets = run.item(key).is_some_and(|list| list.is_array());
        if is_in_brackets && wanted.made_of().is_empty() && !part.is_known_to_every_yw() {
            gone.push(Gone::Key(key));
        }
    }
    if !gone.is_empty() {
        *document = without(document.to_string(), &gone)?.parse().ok()?;
    }
    Some(())
}

/// Where something that goes stands in a text.
struct Cut {
    /// The lines above it, from the end of what is before it. They end where its own line begins.
    above: Range<usize>,
    /// From its first sign to its last.
    itself: Range<usize>,
    /// The comments between its brackets, on lines of their own. The rows are gone, so they are about
    /// none of them.
    left: String,
}

/// The `text` without what is `gone` and what is written about it.
fn without(mut text: String, gone: &[Gone]) -> Option<String> {
    let mut cuts = {
        let document = Document::parse(text.as_str()).ok()?;
        let run = document.as_table().get("run")?;
        let cuts = gone.iter().map(|gone| cut_of(&text, run, gone));
        cuts.collect::<Option<Vec<_>>>()?
    };
    // From the last one on, so that the others stay where they were found.
    cuts.sort_by_key(|cut| Reverse(cut.itself.start));
    for cut in cuts {
        cut.make(&mut text)?;
    }
    Some(text)
}

/// Where what is `gone` from the table `run` stands in the `text`.
fn cut_of(text: &str, run: &Item, gone: &Gone) -> Option<Cut> {
    let line_of = |at: usize| Some(text.get(..at)?.rfind('\n').map_or(0, |end| end + 1));
    let (prefix, itself, left) = match gone {
        Gone::Key(key) => {
            let (key, item) = run.as_table_like()?.get_key_value(key)?;
            let (start, list) = (key.span()?.start, item.span()?);
            // The keys before it are on its line in a table that is not between braces.
            let start = if run.is_table() {
                line_of(start)?
            } else {
                start
            };
            let within = text.get(list.start + 1..list.end - 1)?;
            // What is on the line of the first bracket is about the whole list.
            let (_, lines) = within.split_once('\n').unwrap_or_default();
            let lines = lines
                .trim()
                .lines()
                .map(|line| line.trim().to_owned() + "\n");
            (key.leaf_decor().prefix(), start..list.end, lines.collect())
        }
        Gone::Row(key, at) => {
            let table = run
                .as_table_like()?
                .get(key)?
                .as_array_of_tables()?
                .get(*at)?;
            let header = table.span()?;
            let values = table.get_values();
            let ends = values
                .iter()
                .filter_map(|(_, value)| Some(value.span()?.end));
            let end = ends.fold(header.end, usize::max);
            (table.decor().prefix(), header.start..end, String::new())
        }
    };
    let line = line_of(itself.start)?;
    let from = prefix.and_then(RawString::span);
    let from = from.map_or(line, |prefix| prefix.start.min(line));
    // What begins in the middle of a line is about what stands there, up to its end.
    let above = if line_of(from)? == from {
        from
    } else {
        from + text.get(from..line)?.find('\n')? + 1
    };
    Some(Cut {
        above: above..line,
        itself,
        left,
    })
}

impl Cut {
    /// Takes it out of the `text`, which is as it was up to there.
    fn make(&self, text: &mut String) -> Option<()> {
        let before = text.get(self.above.end..self.itself.start)?;
        let after = text.get(self.itself.end..)?.trim_start_matches(BLANKS);
        let past_comma = after.strip_prefix(',');
        let past_comma = past_comma.map(|rest| rest.trim_start_matches(BLANKS));
        let rest = past_comma.unwrap_or(after);
        if before.trim().is_empty() && (rest.is_empty() || rest.starts_with(['\n', '#'])) {
            let below = rest.split_once('\n').map_or("", |(_, below)| below);
            let end = text.len() - below.len();
            return self.take_lines(text, end);
        }
        let (start, end) = if past_comma.is_some() {
            (self.itself.start, text.len() - rest.len())
        } else {
            // It is the last one of its table, and the comma before it goes too.
            let before = before.trim_end_matches(BLANKS);
            let kept = before.strip_suffix(',').map(str::len);
            let start = kept.map_or(self.itself.start, |kept| self.above.end + kept);
            (start, self.itself.end)
        };
        text.replace_range(start..end, "");
        text.insert_str(self.above.end, &self.left);
        Some(())
    }

    /// Takes out the lines that it has for itself, up to `end`, with the comment right above them.
    fn take_lines(&self, text: &mut String, end: usize) -> Option<()> {
        let next = text.get(end..)?.lines().next();
        let is_followed = next.is_some_and(|line| !line.trim().is_empty());
        let (_, own) = part_above(text.get(self.above.clone())?);
        // The blank line above goes too, where nothing is left for it to part.
        let is_parted = is_followed || !self.left.is_empty();
        let mut stays = String::new();
        if is_parted && opens_blank(own) {
            stays.push('\n');
        }
        stays.push_str(&self.left);
        if is_followed && !self.left.is_empty() {
            stays.push('\n');
        }
        text.replace_range(self.above.end - own.len()..end, &stays);
        Some(())
    }
}

/// What can stand between two signs on one line.
const BLANKS: [char; 2] = [' ', '\t'];

/// Has the list `key` of the table `run` hold these texts.
fn put_texts(run: &mut Place<'_>, key: &str, rows: &[WantedRow<String>]) -> Option<()> {
    let Some(list) = run.item(key) else {
        run.set(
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

/// Has the list `key` of the table `run` hold these commands, and gives the places of the tables that are
/// left in it and are to go.
fn put_named(
    run: &mut Place<'_>,
    key: &str,
    rows: &[WantedRow<NamedCommand>],
    as_on_windows: bool,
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
        return put_tables(tables, rows, as_on_windows);
    }
    let new = |row: &WantedRow<NamedCommand>| (row.was, Value::InlineTable(InlineTable::new()));
    let placed = rows.iter().map(new).collect();
    arrange(list.as_array_mut()?, placed, |at, value| {
        let table = Place::Inline(value.as_inline_table_mut()?);
        say(table, &rows.get(at)?.is, as_on_windows)
    })?;
    Some(Vec::new())
}

/// Has the list hold these commands, each in a table under a header of its own, and gives the places of
/// the tables that are to go. A command stands where the file had one: other tables can stand between
/// them, and so can comments that are about none of them.
fn put_tables(
    list: &mut ArrayOfTables,
    rows: &[WantedRow<NamedCommand>],
    as_on_windows: bool,
) -> Option<Vec<usize>> {
    let mut had: Vec<Option<Table>> = std::mem::take(list).into_iter().map(Some).collect();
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
        say(Place::Table(&mut table), &row.is, as_on_windows)?;
        tables.insert(place, table);
    }
    let mut gone = Vec::new();
    for (at, table) in had.into_iter().enumerate() {
        // A new command can stand where one goes.
        if let Some(table) = table
            && !tables.contains_key(&at)
        {
            tables.insert(at, table);
            gone.push(at);
        }
    }
    list.extend(tables.into_values());
    Some(gone)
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

/// Has the table of a row say this command.
fn say(mut row: Place<'_>, command: &NamedCommand, as_on_windows: bool) -> Option<()> {
    for (key, says) in [("name", command.name()), ("command", command.command())] {
        if row.item(key).and_then(|item| item.as_str()) == Some(says) {
            continue;
        }
        let value = if as_on_windows && says.contains('\n') {
            // A text of JSON is one of TOML too, and has its line breaks as signs.
            serde_json::to_string(says).ok()?.parse().ok()?
        } else {
            Value::from(says)
        };
        row.set(key, value);
    }
    Some(())
}
