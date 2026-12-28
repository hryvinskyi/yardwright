//! Which files a person can have copied into the trees of runs.

use super::copied::*;

fn list(rows: &[&str]) -> Result<CopiedPaths, CopiedPathsError> {
    CopiedPaths::parse(rows.iter().map(|row| (*row).to_owned()).collect())
}

#[test]
fn a_path_leads_from_the_top_of_the_checkout_to_something_git_does_not_own() {
    let longest = "a".repeat(CopiedPath::MAX_BYTES);
    for path in [
        "config/local.toml",
        "fixtures/private data/[a]*.key",
        ".gitignored/.github/git~10",
        longest.as_str(),
    ] {
        assert_eq!(CopiedPath::parse(path).unwrap().as_str(), path);
    }

    use CopiedPathError::{Absolute, Character, Empty, GitsOwn, Long, Part};
    for (path, why) in [
        ("", Empty),
        (&format!("{longest}a"), Long),
        ("/config/local.toml", Absolute),
        ("config//local.toml", Part),
        ("config/", Part),
        ("./config", Part),
        ("config/../../local.toml", Part),
        ("config\\local.toml", Character),
        ("C:/config", Character),
        ("config/local\n.toml", Character),
        ("config/\u{200b}local.toml", Character),
        (".git/config", GitsOwn),
        ("vendor/.GIT/config", GitsOwn),
        (".git. ./config", GitsOwn),
        ("Git~1/config", GitsOwn),
    ] {
        assert_eq!(CopiedPath::parse(path), Err(why), "{path:?}");
    }
}

/// What a folder holds is not named by a person, so its names can have characters that a row cannot.
#[test]
fn gits_own_directory_is_known_by_each_name_a_system_opens_it_under() {
    for name in [".git", ".g\u{200c}it", ".git::$INDEX_ALLOCATION"] {
        assert!(is_gits_own(name), "{name:?}");
    }
    assert!(!is_gits_own("10:30.git"));
}

#[test]
fn a_list_names_the_row_that_cannot_stand_in_it() {
    let rows: Vec<String> = (0..=CopiedPaths::MAX).map(|row| row.to_string()).collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let full = list(&rows[1..]).unwrap();
    assert_eq!(full.iter().count(), CopiedPaths::MAX);
    assert_eq!(list(&rows), Err(CopiedPathsError::Many));

    let refused = |rows: &[&str]| list(rows).unwrap_err().to_string();
    let twice = refused(&["config/local.toml", "fixtures", "config/local.toml"]);
    assert!(twice.contains("config/local.toml"), "{twice}");
    let hidden = refused(&["fixtures", "config/\u{200b}local.toml"]);
    assert!(hidden.contains("config/\\u{200b}local.toml"), "{hidden}");
}
