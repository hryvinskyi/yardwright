//! The metadata of two changes, key by key.

use std::collections::HashMap;

use super::{Conflict, Merged, Text, bare};
use crate::change::Replacement;
use crate::place::Span;

/// Metadata as keys, each once and on lines of its own.
struct Keys<'t> {
    /// A key and its lines.
    all: Vec<(&'t str, Span)>,
    /// The number of each key.
    at: HashMap<&'t str, usize>,
    /// Where the first key belongs, and where the last one ends.
    inside: Span,
}

impl Keys<'_> {
    fn of(&self, key: &str) -> Option<Span> {
        self.all.get(*self.at.get(key)?).map(|&(_, span)| span)
    }
}

/// Merges the metadata, and says whether there are any then.
pub(super) fn merge(
    base: &Text<'_>,
    current: &Text<'_>,
    other: &Text<'_>,
    merged: &mut Merged,
) -> bool {
    let whole = |text: &Text<'_>| text.note.front.as_ref().map(|front| front.span);
    let place = |text: &Text<'_>| whole(text).unwrap_or(Span::empty(text.body()));
    let was_said = lines_of(place(base).of(base.text));
    let this_said = lines_of(place(current).of(current.text));
    let that_said = lines_of(place(other).of(other.text));
    if that_said == was_said || that_said == this_said {
        return whole(current).is_some();
    }
    if this_said == was_said {
        let text = written(&that_said, current);
        merged.changes.push(Replacement {
            at: place(current),
            text,
        });
        return whole(other).is_some();
    }
    let none = Keys {
        all: Vec::new(),
        at: HashMap::new(),
        inside: Span::empty(base.body()),
    };
    let known = if whole(base).is_none() {
        Some(none)
    } else {
        keys_of(base)
    };
    if let (Some(known), Some(mine), Some(theirs)) = (known, keys_of(current), keys_of(other)) {
        by_key((base, &known), (current, &mine), (other, &theirs), merged);
    } else {
        merged.conflicts.push(Conflict {
            base: place(base),
            current: place(current),
            other: place(other),
        });
    }
    whole(current).is_some()
}

fn by_key(
    (base, known): (&Text<'_>, &Keys<'_>),
    (current, mine): (&Text<'_>, &Keys<'_>),
    (other, theirs): (&Text<'_>, &Keys<'_>),
    merged: &mut Merged,
) {
    // Where a new key belongs: behind the one that it stands behind in the other text, and behind those that
    // the current text put there.
    let place_from = |mut count: usize| {
        while mine
            .all
            .get(count)
            .is_some_and(|(key, _)| known.of(key).or(theirs.of(key)).is_none())
        {
            count += 1;
        }
        let above = count.checked_sub(1).and_then(|above| mine.all.get(above));
        Span::empty(above.map_or(mine.inside.start, |(_, span)| span.end))
    };
    let mut place = place_from(0);
    let mut changes = Vec::new();
    let new = theirs.all.iter().map(|&(key, span)| (key, Some(span)));
    let gone = known
        .all
        .iter()
        .filter(|(key, _)| theirs.of(key).is_none())
        .map(|&(key, _)| (key, None));
    for (key, that) in new.chain(gone) {
        let (was, this) = (known.of(key), mine.of(key));
        let was_said = was.map(|span| Said::of(span.of(base.text)));
        let this_said = this.map(|span| Said::of(span.of(current.text)));
        let that_said = that.map(|span| Said::of(span.of(other.text)));
        if let Some(at) = mine.at.get(key) {
            place = place_from(at + 1);
        }
        let at = this.unwrap_or(place);
        match put_together(was_said.as_ref(), this_said.as_ref(), that_said.as_ref()) {
            Ok(new) if new == this_said => {}
            Ok(new) => {
                let lines = new.map_or_else(Vec::new, |new| [new.words, new.empty].concat());
                let text = written(&lines, current);
                changes.push(Replacement { at, text });
            }
            Err(BothChanged) => merged.conflicts.push(Conflict {
                base: was.unwrap_or(Span::empty(known.inside.end)),
                current: at,
                other: that.unwrap_or(Span::empty(theirs.inside.end)),
            }),
        }
    }
    changes.sort_by_key(|change| change.at);
    merged.changes.append(&mut changes);
}

/// The lines of a key, and the empty ones behind them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Said<'t> {
    words: Vec<&'t str>,
    empty: Vec<&'t str>,
}

impl<'t> Said<'t> {
    fn of(text: &'t str) -> Self {
        let words = lines_of(text);
        let lines = text.split_inclusive('\n').map(bare);
        Self {
            empty: lines.skip(words.len()).collect(),
            words,
        }
    }
}

struct BothChanged;

/// What a key comes to of what it `was`, is in the current text and is in the other one.
fn put_together<'t>(
    was: Option<&Said<'t>>,
    this: Option<&Said<'t>>,
    that: Option<&Said<'t>>,
) -> Result<Option<Said<'t>>, BothChanged> {
    let words = |said: Option<&Said<'t>>| said.map(|said| said.words.clone());
    let new = if words(that) == words(was) || words(that) == words(this) {
        this
    } else if words(this) == words(was) {
        that
    } else {
        return Err(BothChanged);
    };
    let mut new = new.cloned();
    if let (Some(new), Some(was), Some(this), Some(that)) = (&mut new, was, this, that) {
        let empty = if this.empty == was.empty { that } else { this };
        new.empty.clone_from(&empty.empty);
    }
    Ok(new)
}

/// The metadata of `text` as keys, if they are such.
fn keys_of<'t>(text: &'t Text<'_>) -> Option<Keys<'t>> {
    let front = text.note.front.as_ref()?;
    let is_apart = |at: usize| {
        text.text
            .get(..at)
            .is_some_and(|before| before.ends_with('\n'))
    };
    let first = front
        .entries
        .first()
        .map_or(front.inside.end, |entry| entry.span.start);
    let head = Span::new(front.inside.start, first);
    let has_head = !head.of(text.text).trim().is_empty();
    if has_head && front.entries.is_empty() {
        return None;
    }
    // Remarks above the first key have no key of their own.
    let head = has_head.then_some(("", head));
    let entries = front
        .entries
        .iter()
        .map(|entry| (entry.key.as_str(), entry.span));
    let all: Vec<_> = head.into_iter().chain(entries).collect();
    let at: HashMap<_, _> = all
        .iter()
        .enumerate()
        .map(|(at, &(key, _))| (key, at))
        .collect();
    let is_plain = at.len() == all.len() && all.iter().all(|(_, span)| is_apart(span.start));
    is_plain.then_some(Keys {
        all,
        at,
        inside: front.inside,
    })
}

/// `lines` with the line ends of `text`.
fn written(lines: &[&str], text: &Text<'_>) -> String {
    lines
        .iter()
        .flat_map(|line| [line, text.line_end()])
        .collect()
}

/// What the lines of `text` say, without the empty ones behind the last.
fn lines_of(text: &str) -> Vec<&str> {
    let mut lines: Vec<_> = text.split_inclusive('\n').map(bare).collect();
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    lines
}
