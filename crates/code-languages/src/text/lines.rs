//! How a line of a text stands among the others.

use super::kinds::Kind;

/// How far a line is indented.
pub(super) fn depth(line: &str) -> usize {
    let blank = line.chars().take_while(|letter| letter.is_whitespace());
    blank.count()
}

/// How far the first name of a line is indented, and the line from there on. The signs of the entries of
/// a list count as blank.
pub(super) fn first_name(line: &str) -> (usize, &str) {
    let mut rest = line;
    let mut depth_so_far = 0;
    loop {
        depth_so_far += depth(rest);
        rest = rest.trim_start();
        match rest.strip_prefix("- ") {
            Some(entry) => {
                depth_so_far += 2;
                rest = entry;
            }
            None => return (depth_so_far, rest),
        }
    }
}

/// What a line says that is a comment as a whole; none for every other line.
pub(super) fn comment(line: &str, kind: Kind) -> Option<&str> {
    let line = line.trim_start();
    let is_apart = |rest: &&str| rest.is_empty() || rest.starts_with(char::is_whitespace);
    let marked = |mark: &str| line.strip_prefix(mark);
    match kind {
        Kind::Settings => marked("#")
            .or_else(|| marked(";"))
            .or_else(|| marked("//"))
            .or_else(|| marked("--").filter(is_apart)),
        // The sign `#` begins a line for the compiler too, and `*` a pointer.
        Kind::Program => marked("//")
            .or_else(|| marked("/*"))
            .or_else(|| marked("#").filter(is_apart))
            .or_else(|| marked("*").filter(is_apart)),
    }
}

/// Whether a line of settings is empty or a comment, so that it ends nothing.
pub(super) fn is_beside(line: &str) -> bool {
    line.trim().is_empty() || comment(line, Kind::Settings).is_some()
}
