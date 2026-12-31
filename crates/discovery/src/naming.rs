//! What proposals and their rows are called.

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
pub(crate) fn row_of(root: &str, name: &str, kind: &str) -> String {
    let root = root.replace('/', "-");
    match (root.as_str(), name) {
        ("", "") => kind.to_owned(),
        ("", name) => name.to_owned(),
        (root, "") => root.to_owned(),
        (root, name) => format!("{root}-{name}"),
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
