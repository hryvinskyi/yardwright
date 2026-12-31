//! The parts of the form changed in the table of runs.

use std::collections::BTreeMap;

use toml_edit::DocumentMut;

use yw_domain::run::commands::{CommandsPart, NamedCommand, WantedPart};
use yw_settings_text::{Place, value_of};

use crate::run_rows::{Gone, put_rows, put_texts, take_out};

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
            WantedPart::Named(rows) => put_rows(&mut run, key, rows, |_, row, command| {
                say(row, command, as_on_windows)
            })?,
            WantedPart::Texts(rows) => {
                put_texts(&mut run, key, rows)?;
                Vec::new()
            }
        };
        gone.extend(rows.into_iter().map(|at| Gone::key(key).row(at)));
        let is_in_brackets = run.item(key).is_some_and(|list| list.is_array());
        if is_in_brackets && wanted.made_of().is_empty() && !part.is_known_to_every_yw() {
            gone.push(Gone::key(key));
        }
    }
    take_out(document, &gone)
}

/// Has the table of a row say this command.
fn say(mut row: Place<'_>, command: &NamedCommand, as_on_windows: bool) -> Option<()> {
    for (key, says) in [("name", command.name()), ("command", command.command())] {
        if row.item(key).and_then(|item| item.as_str()) == Some(says) {
            continue;
        }
        row.set(key, value_of(says, as_on_windows)?);
    }
    Some(())
}
