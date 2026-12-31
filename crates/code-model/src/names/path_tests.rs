use super::{Directory, PathError, RelativePath};

#[test]
fn a_path_has_one_spelling_and_never_leaves_the_repository() {
    let longest = "a".repeat(1024);
    let too_long = "a".repeat(1025);
    let cases = [
        ("src/lib.rs", Ok(())),
        ("..src/Ім'я файлу.rs", Ok(())),
        (longest.as_str(), Ok(())),
        (too_long.as_str(), Err(PathError::TooLong)),
        ("", Err(PathError::Empty)),
        ("/etc/hosts", Err(PathError::Absolute)),
        ("src//lib.rs", Err(PathError::EmptyPart)),
        ("src/", Err(PathError::EmptyPart)),
        ("src/../../lib.rs", Err(PathError::Dots)),
        ("./lib.rs", Err(PathError::Dots)),
        ("src/a\nb.rs", Err(PathError::Control)),
    ];
    for (text, expected) in cases {
        assert_eq!(RelativePath::parse(text).map(|_| ()), expected, "{text:?}");
    }
}

#[test]
fn a_stored_path_is_held_to_the_same_rules() {
    assert!(serde_json::from_str::<RelativePath>(r#""src/lib.rs""#).is_ok());
    assert!(serde_json::from_str::<RelativePath>(r#""../lib.rs""#).is_err());
    assert!(serde_json::from_str::<Directory>(r#""src/..""#).is_err());
}

#[test]
fn a_directory_holds_what_stands_below_it_and_not_what_only_starts_alike() {
    let path = |text| RelativePath::parse(text).unwrap();
    let mail = Directory::of(path("crates/mail"));
    for (file, below) in [
        ("crates/mail/src/lib.rs", true),
        ("crates/mailer/src/lib.rs", false),
        ("crates/mail", false),
    ] {
        assert_eq!(mail.holds(&path(file)), below, "{file}");
        assert!(Directory::root().holds(&path(file)), "{file}");
    }
}
