//! The names a try gives its project and its admin, made from the names this computer has already.

use yw_domain::handle::Handle;
use yw_domain::member::DisplayName;
use yw_domain::project::ProjectSlug;

/// The most characters of a project's name and of a member's handle.
const LONGEST: usize = 32;

/// The project's name where the folder's has no letter or digit a project may be named by.
const SOME_PROJECT: &str = "project";

/// The admin's handle where the person's name has none.
const SOME_ADMIN: &str = "admin";

/// The project of a folder of this name.
pub fn project(folder: &str) -> Option<ProjectSlug> {
    [&slug(folder), SOME_PROJECT]
        .into_iter()
        .find_map(|name| ProjectSlug::parse(name).ok())
}

/// The handle of the person this computer knows by `user`.
pub fn admin(user: &str) -> Option<Handle> {
    [&slug(user), SOME_ADMIN]
        .into_iter()
        .find_map(|name| Handle::parse(name).ok())
}

/// The name the admin is shown by: `full` where that can be one, their handle otherwise.
pub fn shown(full: Option<&str>, admin: &Handle) -> String {
    full.and_then(|full| DisplayName::parse(full).ok())
        .map_or_else(|| admin.to_string(), |name| name.to_string())
}

/// `name` in lower case, with one `-` for each run of characters that are no letter or digit of ASCII.
fn slug(name: &str) -> String {
    let mut slug = String::new();
    for c in name.chars().map(|c| c.to_ascii_lowercase()) {
        if slug.len() == LONGEST {
            break;
        }
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_of_any_name_makes_a_project() {
        let long = "a".repeat(31);
        for (folder, expected) in [
            ("widgets", "widgets"),
            ("Widgets_API v2", "widgets-api-v2"),
            ("..widgets..", "widgets"),
            ("café", "caf"),
            ("Проєкт", "project"),
            ("", "project"),
            (&format!("{long}b-c"), &format!("{long}b")),
            (&format!("{long} b"), &long),
        ] {
            assert_eq!(project(folder).unwrap().as_str(), expected, "{folder}");
        }
    }

    #[test]
    fn a_person_is_shown_by_the_name_git_knows_and_by_their_handle_without_one() {
        let handle = admin("Alice.Example").unwrap();
        assert_eq!(handle.as_str(), "alice-example");
        assert_eq!(shown(Some(" Alice Example "), &handle), "Alice Example");
        for unusable in [None, Some(""), Some("Alice\u{7}")] {
            assert_eq!(shown(unusable, &handle), "alice-example");
        }
        assert_eq!(admin("Аліса").unwrap().as_str(), "admin");
    }
}
