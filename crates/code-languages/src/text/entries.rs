//! The entries of a text that have the name of a secret in one setting and its value in another, as
//! `name: DB_PASSWORD` with `value: ...` beside it.

use super::lines::{depth, first_name, is_beside};
use super::settings::{EntryName, Setting, entry_names, section, value_setting};

/// The entries that are not ended yet and whose names speak of a secret.
#[derive(Default)]
pub(super) struct Entries(Vec<Entry>);

struct Entry {
    /// How far the line of its name is indented.
    depth: usize,
    /// Whether that line begins with a bracket, so that what stands further in may be of the entry too.
    is_bracketed: bool,
    name: EntryName,
}

impl Entries {
    /// Takes in the next line, and gives the setting in it that has the value of a secret. Of a value
    /// that stands on a line before its name nothing is known here.
    pub(super) fn secret_value<'l>(&mut self, line: &'l str) -> Option<Setting<'l>> {
        let is_comment = is_beside(line);
        let (depth_of_name, begins) = first_name(line);
        if !is_comment {
            let depth = depth(line);
            let is_section = section(line).is_some();
            self.0
                .retain(|entry| depth > entry.depth || depth == entry.depth && !is_section);
        }
        let mut has_secret = false;
        for (name, is_secret) in entry_names(line) {
            if is_secret {
                has_secret = true;
                self.0.retain(|entry| entry.depth != depth_of_name);
                self.0.push(Entry {
                    depth: depth_of_name,
                    is_bracketed: begins.starts_with(['{', '[', '(', '<']),
                    name,
                });
            } else if !has_secret && !is_comment {
                // A second name of the same kind is that of another entry.
                self.0
                    .retain(|entry| entry.depth != depth_of_name || entry.name != name);
            }
        }
        let is_of_one = has_secret
            || self.0.iter().any(|entry| {
                is_comment
                    || depth_of_name == entry.depth
                    || entry.is_bracketed && depth_of_name > entry.depth
            });
        if is_of_one { value_setting(line) } else { None }
    }
}
