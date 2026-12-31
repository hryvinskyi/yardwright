//! How texts of the project get into commands and before a person.

use std::collections::BTreeMap;

use crate::found::{Command, Runs};

/// How much of a script is shown.
const SHOWN: usize = 120;

/// `path` as one word for a shell.
pub(crate) fn quoted(path: &str) -> String {
    let is_plain =
        |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '+' | '@');
    if path.chars().all(is_plain) {
        return path.to_owned();
    }
    format!("'{}'", path.replace('\'', r"'\''"))
}

/// `command` of the package in the folder `root` as one from the top.
pub(crate) fn placed(root: &str, command: &str) -> String {
    if root.is_empty() {
        return command.to_owned();
    }
    // A shell takes a word that begins so for an option.
    let here = if root.starts_with('-') { "./" } else { "" };
    format!("cd {here}{} && {command}", quoted(root))
}

/// The command line `text`, with the program that it starts.
pub(crate) fn command(text: String) -> Command {
    let in_folder = text.strip_prefix("cd ");
    let own = in_folder.and_then(|text| text.split_once(" && "));
    let own = own.map_or(&*text, |(_, own)| own);
    let is_plain = !own.contains([';', '|', '&', '<', '>', '(', '`', '$']);
    let first = own.split(' ').next().unwrap_or_default();
    let is_a_name = |word: &str| {
        let mut signs = word.chars();
        !word.is_empty()
            && signs.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'))
    };
    Command {
        program: (is_plain && is_a_name(first)).then(|| first.to_owned()),
        text,
    }
}

/// Whether a script of this `name` can stand in a command as it is.
pub(crate) fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | ':' | '@' | '+')
        })
}

/// The beginning of the `script`.
pub(crate) fn beginning(script: &str) -> Runs {
    let all = script.chars().count();
    Runs {
        text: script.chars().take(SHOWN).collect(),
        more: all.saturating_sub(SHOWN),
    }
}

/// The line, counted from one, where each key stands first from the `section` on in this JSON `text`.
pub(crate) fn lines_of<'t>(text: &'t str, section: &str) -> BTreeMap<&'t str, usize> {
    let mut lines = BTreeMap::new();
    for (at, line) in (1..).zip(text.lines()) {
        let parts: Vec<&str> = line.split('"').collect();
        for (key, after) in parts.iter().zip(parts.iter().skip(1)) {
            let is_key = after.trim_start().starts_with(':');
            if is_key && (*key == section || !lines.is_empty()) {
                lines.entry(*key).or_insert(at);
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_told_only_where_a_line_plainly_starts_one_of_the_machine() {
        for (line, program) in [
            ("cargo test", Some("cargo")),
            ("cd web && npm run test", Some("npm")),
            ("g++-14 -v", Some("g++-14")),
            // What the project brings along is there once the tree is ready.
            ("vendor/bin/phpstan analyse", None),
            ("./gradlew test", None),
            ("CI=1 make test", None),
            (". tools/activate && make test", None),
            ("set -e; make test", None),
            ("cd web && $RUNNER test", None),
        ] {
            assert_eq!(
                command(line.to_owned()).program.as_deref(),
                program,
                "{line}"
            );
        }
    }
}
