//! Files that are there for tests.

use yw_code_model::names::RelativePath;

/// Whether a path is that of a file for tests by what several languages have in common: a directory
/// that is named for tests, `test_` before a name, or `.test.` or `.spec.` in it. What only one
/// language does is for its adapter to add.
pub fn is_for_tests(path: &RelativePath) -> bool {
    path.parts().any(|part| {
        matches!(part, "tests" | "test" | "__tests__" | "spec")
            || part.starts_with("test_")
            || part.contains(".test.")
            || part.contains(".spec.")
    })
}
