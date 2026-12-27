//! A text made fit for people beside this machine: it names no directory of the machine, and where
//! everybody can read it, it closes no issue, attributes the work to nobody and notifies nobody.

use yw_domain::run::questions::{Questions, QuestionsError};
use yw_domain::run::story::plain_line;

use super::closing::{attribution, has_disallowed_commit_text, without_closings};
use super::markdown;

/// `text` as one line of plain text that everybody may read, without the directories in `private`.
/// It keeps its words where it begins like an attribution or would close an issue.
pub(super) fn public_line(text: &str, private: &[&str]) -> String {
    let line = without_directories(&plain_line(text), private);
    let line = match attribution(&line) {
        Some((key, said)) => format!("{} -{said}", key.trim_end()),
        None => line,
    };
    without_closings(&line).trim().to_owned()
}

/// `text` as Markdown that everybody may read, without the directories in `private` and without the
/// lines that attribute the work to somebody.
pub(super) fn public_text(text: &str, private: &[&str]) -> String {
    // A forge ends a line at a carriage return too, with or without a line feed after it.
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = without_directories(&text, private);
    let kept: Vec<&str> = text
        .lines()
        .filter(|line| attribution(line).is_none())
        .collect();
    let text = without_closings(&kept.join("\n"));
    let has_code = backticks_make_code(&text);
    text.lines()
        .map(|line| without_mentions(line, has_code))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

/// `title` as a pull request may carry it, calling nobody by name; none when nothing of it would
/// be left, or it would act on an issue.
pub(super) fn public_title(title: &str) -> Option<String> {
    let mut before = None;
    let title: String = plain_line(title)
        .chars()
        .filter(|&c| {
            let calls = c == '@' && markdown::is_a_name_read_after(before);
            before = Some(c);
            !calls
        })
        .collect();
    (!title.is_empty() && !has_disallowed_commit_text(&title)).then_some(title)
}

/// `text` as people beside this machine may read it: without the directories in `private`, and without
/// control characters other than a new line and a tab.
pub fn public_answer(text: &str, private: &[&str]) -> String {
    let shown: String = without_directories(text, private)
        .chars()
        .filter(|character| !character.is_control() || matches!(character, '\n' | '\t'))
        .collect();
    // A control character can also stand within the name of a directory, which is whole only now.
    without_directories(&shown, private)
}

/// `questions` as people beside this machine may read them: each text and each choice as
/// [`public_answer`] leaves it.
///
/// # Errors
/// [`QuestionsError`] when what is left cannot be put to a person.
pub fn public_questions(
    questions: &Questions,
    private: &[&str],
) -> Result<Questions, QuestionsError> {
    questions.changed(|text| public_answer(text, private))
}

/// `text` without the directories in `private`: a file in one is named by its path from there, and
/// the directory itself is `.`. In the middle of a longer name, or of an address or a path that does
/// not begin at the root of a machine, it is another, as far as [`letters_of_a_name`] can tell. They
/// may stand in any order: a longer one is taken out before a shorter one that holds it, which would
/// leave the rest of its path.
pub(super) fn without_directories(text: &str, private: &[&str]) -> String {
    let mut directories: Vec<&str> = private
        .iter()
        .map(|directory| directory.trim_end_matches('/'))
        .filter(|directory| !directory.is_empty())
        .collect();
    directories.sort_by_key(|directory| std::cmp::Reverse(directory.len()));
    directories
        .into_iter()
        .fold(text.to_owned(), |text, directory| {
            without_directory(&text, directory)
        })
}

fn without_directory(text: &str, directory: &str) -> String {
    let is_of_a_name = letters_of_a_name(directory);
    let mut kept = String::new();
    let mut from = 0;
    for (at, _) in text.match_indices(directory) {
        let (before, rest) = text.split_at(at);
        let after = rest.strip_prefix(directory).unwrap_or_default();
        let begins =
            path_begins(before, is_of_a_name).filter(|_| !name_goes_on(after, is_of_a_name));
        let Some(begins) = begins else {
            continue;
        };
        kept.push_str(text.get(from..begins).unwrap_or_default());
        from = at + directory.len();
        if after.starts_with('/') {
            from += 1;
        } else {
            kept.push('.');
        }
    }
    kept.push_str(text.get(from..).unwrap_or_default());
    kept
}

/// Which characters beside `directory` make it a part of a longer name or path. One outside ASCII
/// that is no blank tells nothing: it can end a word that has no blank after it, or belong to a name.
/// Beside it a directory is cut out on purpose, since it can name a person, also in the middle of an
/// address. One right under the root, as `/root`, stays: it names nobody, and many other paths can
/// hold it.
fn letters_of_a_name(directory: &str) -> fn(char) -> bool {
    if directory.matches(std::path::is_separator).count() > 1 {
        |c| c.is_ascii_alphanumeric()
    } else {
        |c| c.is_ascii_alphanumeric() || !c.is_ascii() && !c.is_whitespace()
    }
}

/// Where in `before` the path begins that goes on with the name of a directory of this machine: at
/// its end, or earlier where another path from the root leads to the same place. `None` when the
/// directory stands in an address or in a path from elsewhere, whose letters are those that
/// `is_of_a_name` knows. An option of one letter, as in `-I/home/al/include`, belongs to no path, nor
/// does the letter of an escaped character, as in `\n`.
fn path_begins(before: &str, is_of_a_name: fn(char) -> bool) -> Option<usize> {
    let is_of_a_path = |c: char| is_of_a_name(c) || matches!(c, '/' | '.' | '_' | '-' | '~');
    let outside = before.trim_end_matches(is_of_a_path);
    let word = before.strip_prefix(outside)?;
    let escaped = outside
        .ends_with('\\')
        .then(|| after_a_letter(word))
        .flatten();
    let path = escaped.unwrap_or(word);
    let path = path
        .strip_prefix('-')
        .and_then(after_a_letter)
        .unwrap_or(path);
    if !path
        .trim_end_matches(['.', '_', '-'])
        .ends_with(is_of_a_name)
    {
        return Some(before.len());
    }
    // Two slashes begin a host. `file://` has a third one, with which the path begins.
    match path.len() - path.trim_start_matches('/').len() {
        0 | 2 => None,
        slashes => Some(before.len() - path.len() + slashes - 1),
    }
}

fn after_a_letter(text: &str) -> Option<&str> {
    text.strip_prefix(|c: char| c.is_ascii_alphabetic())
}

/// Whether `after`, which follows the name of a directory, makes it a longer name. A full stop, a `_`
/// or a `-` does only when more of a name follows it: otherwise it is a mark around the name.
fn name_goes_on(after: &str, is_of_a_name: fn(char) -> bool) -> bool {
    after
        .trim_start_matches(['.', '_', '-'])
        .starts_with(is_of_a_name)
}

/// `line` with nobody notified by it. A forge reads no name in code, which stays as it is: every
/// second part between backticks, where the text `has_code`.
fn without_mentions(line: &str, has_code: bool) -> String {
    line.split('`')
        .enumerate()
        .map(|(at, part)| {
            if at % 2 == 0 || !has_code {
                calling_nobody(&with_plain_signs(part))
            } else {
                part.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("`")
}

/// Whether every pair of backticks on a line of `text` makes code, and no other backtick does. One
/// without its pair, or a run of several, pairs with others elsewhere, and what stands around can take
/// one in. Wrong guesses are on one side only: code that is not seen as such calls nobody either.
fn backticks_make_code(text: &str) -> bool {
    // Between the names and the cells of a table stands a line of marks alone.
    let has_table = text
        .lines()
        .any(|line| line.contains('-') && !line.contains(char::is_alphabetic));
    text.lines().all(|line| {
        let parts: Vec<&str> = line.split('`').collect();
        // The name of a link that is defined on this line can hold one too.
        !line.contains("``")
            && !line.contains("]:")
            && !parts.len().is_multiple_of(2)
            && parts.chunks(2).all(|pair| match pair {
                // A `|` ends a cell of a table inside code too.
                [plain, code] => {
                    !begins_what_can_go_on(plain)
                        && !takes_in_what_follows(plain)
                        && !(has_table && code.contains('|'))
                }
                plain => !plain.iter().copied().any(begins_what_can_go_on),
            })
    })
}

/// Whether `plain`, Markdown outside code, can hold the beginning of a tag or of what a link leads to.
/// Both can go on past a backtick, and on the next line.
fn begins_what_can_go_on(plain: &str) -> bool {
    let is_whole = |destination: &str| {
        destination.split_once(')').is_some_and(|(address, _)| {
            !address.contains(|c: char| c.is_whitespace() || matches!(c, '(' | '\\'))
        })
    };
    // An address of mail in `<` and `>` can begin with a backtick too.
    let is_tag = |after: &str| !after.starts_with(char::is_whitespace);
    plain.split('<').skip(1).any(is_tag) || plain.split("](").skip(1).any(|link| !is_whole(link))
}

/// Whether the backtick right after `plain`, Markdown outside code, belongs to an address or is a
/// plain character.
fn takes_in_what_follows(plain: &str) -> bool {
    markdown::ends_in_an_address(plain) || plain.ends_with('\\')
}

/// `text`, which is Markdown without code, with an `@` for every named character that stands for one:
/// a forge reads a name after it all the same.
fn with_plain_signs(text: &str) -> String {
    let mut plain = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        plain.push_str(before);
        rest = if let Some((_, after)) = after.split_once(';').filter(|(name, _)| is_at(name)) {
            plain.push('@');
            after
        } else {
            plain.push('&');
            after
        };
    }
    plain.push_str(rest);
    plain
}

/// Whether `&name;` stands for `@`.
fn is_at(name: &str) -> bool {
    let number = name.strip_prefix('#').and_then(|number| {
        match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => number.parse(),
        }
        .ok()
    });
    name == "commat" || number == Some(u32::from('@'))
}

/// `text`, which is Markdown without code, with no `@` in it by which a forge reads a name: in the
/// path of an address it is written as addresses write it, and elsewhere no name follows it.
fn calling_nobody(text: &str) -> String {
    let mut quiet = String::new();
    let mut before = None;
    let mut at = 0;
    while let Some(character) = text.get(at..).and_then(|rest| rest.chars().next()) {
        if let Some(address) = markdown::address_at(text, at) {
            quiet.push_str(&markdown::calling_nobody(address));
            at += address.len();
            before = None;
            continue;
        }
        quiet.push(character);
        if character == '@' && markdown::is_a_name_read_after(before) {
            quiet.push_str(markdown::NO_NAME);
        }
        at += character.len_utf8();
        before = Some(character);
    }
    quiet
}

#[cfg(test)]
#[path = "public_tests.rs"]
mod tests;
