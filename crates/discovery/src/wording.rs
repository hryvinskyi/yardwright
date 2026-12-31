//! How texts of the project get into commands and before a person.

use crate::found::Runs;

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

/// The line, counted from one, where `key` stands after the `section` in this JSON `text`.
pub(crate) fn line_of(text: &str, section: &str, key: &str) -> Option<usize> {
    let (section, key) = (format!("\"{section}\""), format!("\"{key}\""));
    let stands = |line: &str, word: &str| {
        let after = line.split_once(word).map(|(_, after)| after.trim_start());
        after.is_some_and(|after| after.starts_with(':'))
    };
    let mut lines = (1..)
        .zip(text.lines())
        .skip_while(|(_, line)| !stands(line, &section));
    lines.find(|(_, line)| stands(line, &key)).map(|(at, _)| at)
}
