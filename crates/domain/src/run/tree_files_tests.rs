//! The names of files a machine tells, the word they are looked for by, and how both travel.

use serde_json::{Value, from_value, json, to_value};

use super::ask::RunWant;
use super::setup::SetupWant;
use super::tree_files::{SoughtName, SoughtNameError, TreeFiles, TreeFilesError};
use crate::paths::RelPath;

/// This many names of this many bytes each.
fn names(count: usize, bytes: usize) -> Vec<RelPath> {
    let name = |n: usize| RelPath::parse(&format!("{n:0bytes$}")).unwrap();
    (0..count).map(name).collect()
}

#[test]
fn a_list_of_files_is_refused_beyond_5000_names_and_beyond_256_kib_of_them() {
    let refused = |names| TreeFiles::new(names, true).err();
    assert_eq!(refused(names(5000, 8)), None);
    assert_eq!(refused(names(5001, 8)), Some(TreeFilesError::TooMany));
    let mut longest = names(64, 4096);
    assert_eq!(refused(longest.clone()), None);
    longest.push(RelPath::parse("a").unwrap());
    assert_eq!(refused(longest), Some(TreeFilesError::TooLong));
}

#[test]
fn a_file_is_offered_only_when_its_name_is_seen_as_it_is() {
    assert!(TreeFiles::may_name("нотатки/a b.md"));
    for name in [
        "two\nlines.rs",
        "fees\u{2028}.rs",
        "fees\u{202e}sr.exe",
        "fees\u{e0061}.rs",
    ] {
        assert!(!TreeFiles::may_name(name), "{name:?}");
    }
    let names = ["fees.rs", "fees\u{e0061}.rs"].map(|name| RelPath::parse(name).unwrap());
    let refused = TreeFiles::new(names.to_vec(), true);
    assert_eq!(refused, Err(TreeFilesError::Unseen));
}

#[test]
fn a_list_that_is_read_keeps_the_order_and_the_word_of_the_machine_and_the_same_bounds() {
    let told = json!({"names": ["src/z.rs", "нотатки/a b.md"], "whole": false});
    let read: TreeFiles = from_value(told.clone()).unwrap();
    assert_eq!(to_value(read).unwrap(), told);
    let many = json!({"names": names(5001, 8), "whole": false});
    for unread in [many, json!({"names": []})] {
        assert!(from_value::<TreeFiles>(unread).is_err());
    }
}

/// What reading says goes to a log, which is no place for the names of a member's files.
#[test]
fn why_a_list_was_not_read_repeats_nothing_of_it() {
    for unread in [
        json!({"names": "plans/secret.md", "whole": true}),
        json!({"names": ["../plans/secret.md"], "whole": true}),
        json!({"names": [], "whole": "plans/secret.md"}),
        json!({"names": ["plans/secret\u{202e}.md"], "whole": true}),
    ] {
        let why = from_value::<TreeFiles>(unread.clone()).unwrap_err();
        assert!(!why.to_string().contains("secret"), "{why} of {unread}");
    }
}

#[test]
fn files_are_looked_for_by_1_to_200_characters_of_any_alphabet_on_one_line() {
    let longest = "ї".repeat(200);
    assert_eq!(SoughtName::parse(&longest).unwrap().as_str(), longest);
    for text in ["", &format!("{longest}ї"), "a\nb"] {
        assert_eq!(SoughtName::parse(text), Err(SoughtNameError), "{text:?}");
    }
}

#[test]
fn an_ask_for_files_says_what_is_looked_for_only_when_something_is() {
    let sought = || SoughtName::parse("ask").unwrap();
    for (sought, told) in [
        (None, json!({"want": "files"})),
        (Some(sought()), json!({"want": "files", "sought": "ask"})),
    ] {
        let of_a_run = RunWant::Files {
            sought: sought.clone(),
        };
        let of_a_checkout = SetupWant::Files { sought };
        let sent: [Value; 2] = [
            to_value(&of_a_run).unwrap(),
            to_value(&of_a_checkout).unwrap(),
        ];
        assert_eq!(sent, [told.clone(), told.clone()]);
        assert_eq!(from_value::<RunWant>(told.clone()).unwrap(), of_a_run);
        assert_eq!(from_value::<SetupWant>(told).unwrap(), of_a_checkout);
    }
}
