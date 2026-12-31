//! Something taken out of the text of a file with the comments that are about it. It is cut out of the text
//! and not out of the table, so that every other comment stands where it stood, whatever comes after it.

use std::cmp::Reverse;
use std::ops::Range;

use toml_edit::{Item, RawString};

/// Where something that goes stands in a text.
pub struct Cut {
    /// The lines above it, from the end of what is before it. They end where its own line begins.
    above: Range<usize>,
    /// From its first sign to its last.
    itself: Range<usize>,
    /// What stays in its place, on lines of its own.
    left: String,
}

/// The place at which the line of `at` begins.
fn line_of(text: &str, at: usize) -> Option<usize> {
    Some(text.get(..at)?.rfind('\n').map_or(0, |end| end + 1))
}

/// The `text` without what the `cuts` name and what is written about it.
pub fn without(mut text: String, mut cuts: Vec<Cut>) -> Option<String> {
    // From the last one on, so that the others stay where they were found.
    cuts.sort_by_key(|cut| Reverse(cut.itself.start));
    for cut in cuts {
        cut.make(&mut text)?;
    }
    Some(text)
}

impl Cut {
    /// That of what stands at `itself` in the `text`, with `prefix` written above it.
    pub fn of(text: &str, itself: Range<usize>, prefix: Option<&RawString>) -> Option<Self> {
        let line = line_of(text, itself.start)?;
        let from = prefix.and_then(RawString::span);
        let from = from.map_or(line, |prefix| prefix.start.min(line));
        // What begins in the middle of a line is about what stands there, up to its end.
        let above = if line_of(text, from)? == from {
            from
        } else {
            from + text.get(from..line)?.find('\n')? + 1
        };
        Some(Self {
            above: above..line,
            itself,
            left: String::new(),
        })
    }

    /// That of the `key` of a `table` of the `text`, with its value.
    pub fn of_key(text: &str, table: &Item, key: &str) -> Option<Self> {
        let (key, item) = table.as_table_like()?.get_key_value(key)?;
        let (start, end) = (key.span()?.start, item.span()?.end);
        // The keys before it are on its line in a table that is not between braces.
        let start = if table.is_table() {
            line_of(text, start)?
        } else {
            start
        };
        Self::of(text, start..end, key.leaf_decor().prefix())
    }

    /// The same that leaves these lines in the place of what goes.
    pub fn leaving(self, left: String) -> Self {
        Self { left, ..self }
    }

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

/// What is written `above` something, parted at the last blank line: the comments that are not about it, and
/// what is.
pub fn part_above(above: &str) -> (&str, &str) {
    let (mut at, mut own) = (0, 0);
    for line in above.split_inclusive('\n') {
        if is_blank(line) {
            own = at;
        }
        at += line.len();
    }
    above.split_at(own)
}

/// Whether the first line of the `text` is a blank one.
pub fn opens_blank(text: &str) -> bool {
    text.split_inclusive('\n').next().is_some_and(is_blank)
}

/// Whether this is a whole line that says nothing.
fn is_blank(line: &str) -> bool {
    line.ends_with('\n') && line.trim().is_empty()
}
