//! A list between brackets put in another order, with the comments that stand beside its rows.
//!
//! The editor knows what stands between two commas, and a person writes the comment of a row after its
//! comma. So what stands between two rows is parted here where the line breaks: what is before that is
//! about the row above, and what is after it about the row below, up to a blank line: a comment above that
//! is about no row, and stays where it is when the rows change their places.

use std::collections::BTreeSet;

use toml_edit::{Array, RawString, Value};

/// How far in a new row stands where none shows it.
const INDENT: &str = "    ";

/// What is written between two rows, or between one and a bracket.
#[derive(Default)]
struct Gap {
    /// On the line of what stands before it.
    beside: String,
    /// On the lines below, up to what stands after it; `None` when that is on the same line.
    above: Option<String>,
}

impl Gap {
    fn of(text: &str) -> Self {
        let (beside, above) = match text.split_once('\n') {
            Some((beside, above)) => (beside, Some(above.to_owned())),
            None => (text, None),
        };
        let beside = beside.to_owned();
        Self { beside, above }
    }
}

/// What is written `above` a row, parted at the last blank line: the comments that are not about the row,
/// and what is.
pub(super) fn part_above(above: &str) -> (&str, &str) {
    let (mut at, mut own) = (0, 0);
    for line in above.split_inclusive('\n') {
        if is_blank(line) {
            own = at;
        }
        at += line.len();
    }
    above.split_at(own)
}

/// The comments `head` that are not about what stands below them, with what is written `above` that.
pub(super) fn join(head: &str, above: &str) -> String {
    let is_parted = head.is_empty() || opens_blank(above);
    let blank = if is_parted { "" } else { "\n" };
    format!("{head}{blank}{above}")
}

/// The comments of several places one below the other, each still parted from the others.
fn stacked(heads: impl Iterator<Item = String>) -> String {
    let heads = heads.filter(|head| !head.is_empty());
    heads
        .reduce(|above, below| join(&above, &below))
        .unwrap_or_default()
}

/// Whether the first line of the `text` is a blank one.
pub(super) fn opens_blank(text: &str) -> bool {
    text.split_inclusive('\n').next().is_some_and(is_blank)
}

/// Whether this is a whole line that says nothing.
fn is_blank(line: &str) -> bool {
    line.ends_with('\n') && line.trim().is_empty()
}

/// The places of a list that its rows get, in their order, where each `was` made of the row at a place or
/// is new. The places of the rows that stay are theirs, whichever of them stands there; a new one gets
/// that of a row that goes, or one past the end.
pub(super) fn places(was: &[Option<usize>]) -> Vec<usize> {
    let mut places: BTreeSet<usize> = was.iter().flatten().copied().collect();
    let new = was.iter().filter(|was| was.is_none()).count();
    let free = (0..).filter(|at| !places.contains(at));
    let free: Vec<_> = free.take(new).collect();
    places.extend(free);
    places.into_iter().collect()
}

/// A row with what is written about it.
struct Row {
    /// The comments above it that are about no row.
    head: String,
    /// On the lines above it, up to it; `None` when it stands on the line of what is before it.
    above: Option<String>,
    value: Value,
    /// The comment on its line.
    beside: String,
}

/// A list taken apart.
struct Parts {
    /// What stands on the line of the first bracket after it.
    opening: String,
    rows: Vec<Row>,
    /// What parts two rows on one line.
    space: String,
    /// What stands before the last bracket and is about no row.
    closing: Gap,
}

impl Parts {
    /// Takes everything out of the `list`.
    fn of(list: &mut Array) -> Self {
        let mut parts = Self {
            opening: String::new(),
            rows: Vec::with_capacity(list.len()),
            space: " ".to_owned(),
            closing: Gap::default(),
        };
        // What stands between a row and its comma is written after the comma from now on.
        let mut before_comma = String::new();
        for value in list.iter() {
            let decor = value.decor();
            let gap = Gap::of(&(before_comma + &text(decor.prefix())));
            before_comma = text(decor.suffix());
            match parts.rows.last_mut() {
                None => parts.opening = gap.beside,
                Some(_) if gap.above.is_none() => parts.space = gap.beside,
                Some(row) => row.beside = remark(gap.beside),
            }
            let (head, above) = match gap.above.as_deref().map(part_above) {
                Some((head, own)) if head.contains('#') => (head.to_owned(), Some(own.to_owned())),
                Some(_) | None => (String::new(), gap.above),
            };
            parts.rows.push(Row {
                head,
                above,
                value: value.clone(),
                beside: String::new(),
            });
        }
        parts.closing = Gap::of(&(before_comma + &text(Some(list.trailing()))));
        match parts.rows.last_mut() {
            None => parts.opening.clone_from(&parts.closing.beside),
            Some(row) if parts.closing.above.is_some() => {
                row.beside = remark(std::mem::take(&mut parts.closing.beside));
            }
            // It is the space before the bracket.
            Some(_) => {}
        }
        list.clear();
        parts
    }

    /// How far in a new row stands; `None` for a list on one line.
    fn indent(&self) -> Option<String> {
        let above = self.rows.iter().rev().find_map(|row| row.above.as_deref());
        // The row itself stands on the last of the lines.
        let indent = above.and_then(|above| above.rsplit('\n').next());
        let indent = indent.or_else(|| self.closing.above.as_ref().map(|_| INDENT));
        indent.map(str::to_owned)
    }
}

/// Has the `list` hold just these rows: the one that stood at the place each names, or else the value it
/// brings. `finish` gets each with its place in the new order.
pub(super) fn arrange(
    list: &mut Array,
    rows: Vec<(Option<usize>, Value)>,
    finish: impl Fn(usize, &mut Value) -> Option<()>,
) -> Option<()> {
    let parts = Parts::of(list);
    let indent = parts.indent();
    let was: Vec<_> = rows.iter().map(|(was, _)| *was).collect();
    let mut heads = Vec::with_capacity(parts.rows.len());
    let mut had = Vec::with_capacity(parts.rows.len());
    for mut row in parts.rows {
        heads.push(std::mem::take(&mut row.head));
        had.push(Some(row));
    }
    let mut heads = heads.into_iter();
    let mut passed = 0;
    // What the line holds after the row before, or after the bracket.
    let mut line = parts.opening;
    for ((at, (was, value)), place) in rows.into_iter().enumerate().zip(places(&was)) {
        let mut row = match was {
            Some(was) => had.get_mut(was)?.take()?,
            None => Row {
                head: String::new(),
                above: indent.clone(),
                value,
                beside: String::new(),
            },
        };
        finish(at, &mut row.value)?;
        let head = stacked(heads.by_ref().take(place + 1 - passed));
        passed = place + 1;
        // A row that was on the line of another one takes a line of its own where a comment ends the
        // line, and where it comes first and is not the one that did.
        let is_parted =
            line.contains('#') || !head.is_empty() || at == 0 && was != Some(0) && indent.is_some();
        let own_line = || indent.clone().unwrap_or_else(|| INDENT.to_owned());
        let prefix = match row.above.or_else(|| is_parted.then(own_line)) {
            Some(above) => format!("{line}\n{}", join(&head, &above)),
            None if at == 0 => line,
            None => parts.space.clone(),
        };
        let decor = row.value.decor_mut();
        decor.set_prefix(prefix);
        decor.set_suffix("");
        list.push_formatted(row.value);
        line = row.beside;
    }
    let head = stacked(heads);
    let closing = match parts.closing.above {
        // Nothing stands below it that it could be taken to be about.
        Some(above) if !above.contains('#') => Some(head + &above),
        Some(above) => Some(join(&head, &above)),
        None => (!head.is_empty()).then_some(head),
    };
    list.set_trailing(match closing {
        Some(above) if list.is_empty() && !line.contains('#') && !above.contains('#') => {
            String::new()
        }
        Some(above) => format!("{line}\n{above}"),
        None if line.contains('#') => format!("{line}\n"),
        None => parts.closing.beside,
    });
    Some(())
}

fn text(raw: Option<&RawString>) -> String {
    let text = raw.and_then(RawString::as_str);
    text.unwrap_or_default().to_owned()
}

/// What is written beside a row; nothing where that is blank space alone.
fn remark(beside: String) -> String {
    if beside.contains('#') {
        beside
    } else {
        String::new()
    }
}
