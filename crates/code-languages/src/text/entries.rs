//! The entries of a text that have the name of a secret in one setting and its value in another, as
//! `name: DB_PASSWORD` with `value: ...` beside it, whichever of the two stands first.

use std::collections::BTreeSet;

use super::carried::{Inside, behind_quote, inside};
use super::kinds::Kind;
use super::lines::{comment, depth, first_name};
use super::settings::{EntryName, OfEntry, of_entries, section, value_setting};

/// Finds the lines whose `value` is that of a secret.
pub(super) struct Entries {
    kind: Kind,
    text: Found,
    /// Those in the comment that the last line was of.
    comment: Found,
    /// How many lines were read.
    count: usize,
    secret: BTreeSet<usize>,
}

/// The entries that are not ended yet, each further in than the one before.
#[derive(Default)]
struct Found {
    entries: Vec<Entry>,
    /// The sign that ends a value which goes on.
    quote: Option<&'static str>,
}

struct Entry {
    /// How far its first line is indented.
    depth: usize,
    /// Whether that line begins with a bracket, so that what stands further in may be of the entry too.
    is_bracketed: bool,
    names: Vec<EntryName>,
    is_secret: bool,
    /// The lines of its values.
    values: Vec<usize>,
    /// Whether a value stood before the first name, so that a value behind a name is of the next entry when
    /// nothing separates the two.
    is_value_first: bool,
    /// How many values stood before the last name.
    before_name: usize,
}

impl Entries {
    pub(super) fn of(kind: Kind) -> Self {
        Self {
            kind,
            text: Found::default(),
            comment: Found::default(),
            count: 0,
            secret: BTreeSet::new(),
        }
    }

    /// Takes in the next line.
    pub(super) fn read(&mut self, line: &str) {
        let number = self.count;
        self.count += 1;
        if self.text.goes_on(line) || line.trim().is_empty() {
            return;
        }
        if let Some(body) = comment(line, self.kind) {
            if !self.comment.goes_on(body) {
                self.comment.read(body, number, &mut self.secret);
            }
            // An older value of the entry around it.
            if let Some(around) = self.text.entries.last_mut()
                && value_setting(body).is_some()
            {
                around.values.push(number);
            }
            return;
        }
        self.comment.end(&mut self.secret);
        self.text.read(line, number, &mut self.secret);
    }

    /// The numbers of the lines, the first of which is zero.
    pub(super) fn finish(mut self) -> BTreeSet<usize> {
        self.comment.end(&mut self.secret);
        self.text.end(&mut self.secret);
        self.secret
    }
}

impl Found {
    /// Whether a line is of the value that an earlier one began.
    fn goes_on(&mut self, line: &str) -> bool {
        let Some(quote) = self.quote else {
            return false;
        };
        if behind_quote(line, quote).is_some() {
            self.quote = None;
        }
        true
    }

    fn read(&mut self, line: &str, number: usize, secret: &mut BTreeSet<usize>) {
        let own_depth = depth(line);
        let (depth, begins) = first_name(line);
        let is_apart = section(line).is_some() || begins_entry(begins);
        while let Some(last) = self
            .entries
            .pop_if(|entry| own_depth < entry.depth || own_depth == entry.depth && is_apart)
        {
            last.end(secret);
        }
        let is_bracketed = begins.starts_with(['{', '[', '(', '<']);
        let mut has_value = false;
        for one in of_entries(line) {
            match one {
                OfEntry::Name(name, is_secret) => {
                    let entry = self.named(depth, is_bracketed, name, secret);
                    if let Some(entry) = entry {
                        entry.names.push(name);
                        entry.is_secret |= is_secret;
                        entry.before_name = entry.values.len();
                    }
                }
                OfEntry::Value => {
                    has_value = true;
                    if let Some(around) = self.entries.last_mut()
                        && around.is_bracketed
                        && around.depth < depth
                    {
                        around.take(number);
                    }
                    if let Some(entry) = self.at(depth, is_bracketed) {
                        entry.take(number);
                    }
                }
            }
        }
        if has_value
            && let Some(value) = value_setting(line)
            && let Inside::Quote(quote) = inside(value.value)
        {
            self.quote = Some(quote);
        }
    }

    /// The entry that a name is of. One that has such a name already is ended by it.
    fn named(
        &mut self,
        depth: usize,
        is_bracketed: bool,
        name: EntryName,
        secret: &mut BTreeSet<usize>,
    ) -> Option<&mut Entry> {
        let is_of_last = self.entries.last().is_some_and(|last| {
            last.depth == depth || last.is_bracketed && last.depth < depth && last.names.is_empty()
        });
        if !is_of_last {
            return self.at(depth, is_bracketed);
        }
        if let Some(last) = self.entries.pop_if(|last| last.names.contains(&name)) {
            let behind = last.values.get(last.before_name..).unwrap_or_default();
            let next = Entry {
                values: if last.is_value_first {
                    behind.to_vec()
                } else {
                    Vec::new()
                },
                is_value_first: last.is_value_first,
                ..Entry::at(last.depth, last.is_bracketed)
            };
            last.end(secret);
            self.entries.push(next);
        }
        self.entries.last_mut()
    }

    /// The entry that is indented so far, a new one when there is none.
    fn at(&mut self, depth: usize, is_bracketed: bool) -> Option<&mut Entry> {
        if self.entries.last().is_none_or(|last| last.depth != depth) {
            self.entries.push(Entry::at(depth, is_bracketed));
        }
        self.entries.last_mut()
    }

    /// Ends all that is open.
    fn end(&mut self, secret: &mut BTreeSet<usize>) {
        for entry in self.entries.drain(..) {
            entry.end(secret);
        }
        self.quote = None;
    }
}

impl Entry {
    const fn at(depth: usize, is_bracketed: bool) -> Self {
        Self {
            depth,
            is_bracketed,
            names: Vec::new(),
            is_secret: false,
            values: Vec::new(),
            is_value_first: false,
            before_name: 0,
        }
    }

    fn take(&mut self, number: usize) {
        self.is_value_first |= self.names.is_empty();
        self.values.push(number);
    }

    fn end(self, secret: &mut BTreeSet<usize>) {
        if self.is_secret {
            secret.extend(self.values);
        }
    }
}

/// Whether a line begins an entry by its bracket. An element that is itself the name or the value is a part
/// of the entry around it.
fn begins_entry(line: &str) -> bool {
    let tag = line.strip_prefix('<').map(|tag| {
        let end = tag.find(|letter: char| !letter.is_alphanumeric());
        end.and_then(|end| tag.split_at_checked(end))
            .map_or(tag, |(name, _)| name)
    });
    match tag {
        Some(tag) => !["name", "key", "value"]
            .iter()
            .any(|part| tag.eq_ignore_ascii_case(part)),
        None => line.starts_with(['{', '[', '(']),
    }
}
