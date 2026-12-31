//! The upkeep of the rendered files: they are written anew, or compared line by line with what the
//! code renders.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

use super::{Change, Part, SurfaceError, compare};

const HEADER: &str = "\
What people and programs outside this repository rely on. It is rendered from the code by
`cargo xtask surface` and is not edited by hand. A line that goes away, a key that becomes required, or one
of an answer that may now be absent or null, breaks a file or a program somebody has.
";

/// Renders the surface into [`FILE`], [`PAGES`] and [`SCHEMAS`], and answers what changed in them.
///
/// # Errors
/// [`SurfaceError`] when the code cannot be read or a file cannot be written.
///
/// [`FILE`]: super::FILE
/// [`PAGES`]: super::PAGES
/// [`SCHEMAS`]: super::SCHEMAS
pub fn write(root: &Path) -> Result<Vec<Change>, SurfaceError> {
    let compared = compare(root)?;
    for (file, rendered) in compared.files {
        let path = root.join(file);
        fs::write(&path, rendered).map_err(|error| SurfaceError::File { path, error })?;
    }
    Ok(compared.changes)
}

/// How the code differs from [`FILE`], [`PAGES`] and [`SCHEMAS`].
///
/// # Errors
/// [`SurfaceError`] when the code or a file cannot be read.
///
/// [`FILE`]: super::FILE
/// [`PAGES`]: super::PAGES
/// [`SCHEMAS`]: super::SCHEMAS
pub fn changes(root: &Path) -> Result<Vec<Change>, SurfaceError> {
    Ok(compare(root)?.changes)
}

/// What a rendered file holds: nothing when there is none.
pub(super) fn held(root: &Path, file: &str) -> Result<String, SurfaceError> {
    let path = root.join(file);
    match fs::read_to_string(&path) {
        Ok(held) => Ok(held),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(SurfaceError::File { path, error }),
    }
}

pub(super) fn render(parts: &[Part]) -> String {
    let mut text = HEADER.to_owned();
    for part in parts {
        text.push_str(&format!("\n[{}]\n", part.title));
        for line in &part.lines {
            text.push_str(line);
            text.push('\n');
        }
    }
    text
}

/// The `change` of a file that is told as a whole, when it does not hold what is `rendered`.
pub(super) fn stale(held: &str, rendered: &str, change: Change) -> Option<Change> {
    (held != rendered).then_some(change)
}

/// The lines that only one of the two texts has, each with the part it is in.
pub(super) fn between(held: &str, rendered: &str) -> Vec<Change> {
    let (held, rendered) = (lines(held), lines(rendered));
    let gone = held.difference(&rendered).cloned();
    let new = rendered.difference(&held).cloned();
    gone.map(|(part, line)| Change::Gone { part, line })
        .chain(new.map(|(part, line)| Change::New { part, line }))
        .collect()
}

/// The lines of a rendered text, each with the part it is in. What stands before the first part is of
/// none.
fn lines(text: &str) -> BTreeSet<(String, String)> {
    let mut part = "the introduction".to_owned();
    let mut lines = BTreeSet::new();
    for line in text.lines().filter(|line| !line.is_empty()) {
        match line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            Some(title) => part = title.to_owned(),
            None => {
                lines.insert((part.clone(), line.to_owned()));
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_went_and_one_that_came_are_each_named_with_their_part() {
        let part = |title, lines: &[&str]| Part {
            title,
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
        };
        let held = render(&[
            part("files", &["name", "size"]),
            part("codes", &["name", "held"]),
        ]);
        let now = render(&[
            part("files", &["name", "size (required)"]),
            part("codes", &["held"]),
        ]);
        let told: Vec<String> = between(&held, &now)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            told,
            [
                "gone from codes: name",
                "gone from files: size",
                "new in files: size (required)",
            ]
        );
        assert_eq!(between(&held, &held), []);
    }

    #[test]
    fn a_schema_that_holds_something_else_than_the_code_says_is_named() {
        let of = |held| {
            stale(
                held,
                "{ \"minimum\": 1 }\n",
                Change::Schema("docs/schemas/a.json"),
            )
        };
        let told = of("{ \"minimum\": 0 }\n").map(|change| change.to_string());
        assert!(told.is_some_and(|told| told.contains("docs/schemas/a.json")));
        assert_eq!(of("{ \"minimum\": 1 }\n"), None);
    }
}
