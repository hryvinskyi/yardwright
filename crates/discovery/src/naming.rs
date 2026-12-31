//! What proposals and their rows are called.

use std::collections::BTreeSet;

use crate::found::Stage;

/// A name like `wanted` that is not `taken`, of at most `longest` characters: `wanted` itself, or with the
/// `kind` of its component, or with a number.
pub fn free_name(wanted: &str, kind: &str, longest: usize, taken: impl Fn(&str) -> bool) -> String {
    let with = |end: &str| {
        let left = longest.saturating_sub(end.chars().count());
        let mut name: String = wanted.chars().take(left).collect();
        name.push_str(end);
        name
    };
    let ends = ["".to_owned(), format!("-{kind}")];
    let numbers = (2_u64..).map(|number| format!("-{number}"));
    let mut names = ends.into_iter().chain(numbers).map(|end| with(&end));
    // There is always a number that no name has yet.
    names.find(|name| !taken(name)).unwrap_or_default()
}

/// What the row of the command `name` for the package in `root` is called when nothing else is.
fn row_of(root: &str, name: &str, kind: &str) -> String {
    let root = root.replace('/', "-");
    match (root.as_str(), name) {
        ("", "") => kind.to_owned(),
        ("", name) => name.to_owned(),
        (root, "") => root.to_owned(),
        (root, name) => format!("{root}-{name}"),
    }
}

/// The names that were given already.
#[derive(Default)]
pub(crate) struct Names {
    ids: BTreeSet<String>,
    rows: BTreeSet<(Stage, String)>,
}

impl Names {
    /// What the proposal `name` is known by, which another reader told of when it is `by` one.
    pub(crate) fn id(
        &mut self,
        by: Option<&str>,
        root: &str,
        kind: &str,
        stage: Stage,
        name: &str,
    ) -> String {
        let stage = match stage {
            Stage::Prepare => "prepare",
            Stage::Check => "check",
        };
        let root = if root.is_empty() { "." } else { root };
        let mut plain = format!("{stage}:{root}:{kind}");
        if !name.is_empty() {
            plain.push(':');
            plain.push_str(name);
        }
        if let Some(by) = by {
            plain = format!("{by}/{plain}");
        }
        let numbered = (2_u64..).map(|number| format!("{plain}-{number}"));
        let mut ids = std::iter::once(plain.clone()).chain(numbered);
        let id = ids.find(|id| !self.ids.contains(id)).unwrap_or_default();
        self.ids.insert(id.clone());
        id
    }

    /// What the row of the proposal `name` is called.
    pub(crate) fn row(
        &mut self,
        root: &str,
        kind: &str,
        stage: Stage,
        name: &str,
        longest: usize,
    ) -> String {
        let is_taken = |row: &str| self.rows.contains(&(stage, row.to_owned()));
        let row = free_name(&row_of(root, name, kind), kind, longest, is_taken);
        self.rows.insert((stage, row.clone()));
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_is_taken_gets_its_kind_and_then_a_number_and_keeps_to_its_length() {
        let taken = |names: &'static [&str]| move |name: &str| names.contains(&name);
        assert_eq!(free_name("test", "npm", 60, taken(&[])), "test");
        assert_eq!(free_name("test", "npm", 60, taken(&["test"])), "test-npm");
        let names = &["test", "test-npm", "test-2"];
        assert_eq!(free_name("test", "npm", 60, taken(names)), "test-3");
        assert_eq!(
            free_name("long-test", "npm", 6, taken(&["long-t"])),
            "lo-npm"
        );
    }
}
