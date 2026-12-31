use yw_code_model::names::RelativePath;

use super::FilePlace;

#[test]
fn only_the_first_file_of_a_library_or_a_program_by_name_has_no_module_above_it() {
    let above = |path: &str| {
        let path = RelativePath::parse(path).unwrap();
        FilePlace::of(&path).above()
    };
    let module = |parts: &[&str]| Some(parts.iter().map(|&part| part.to_owned()).collect());
    for (path, expected) in [
        ("src/lib.rs", None),
        ("src/main.rs", None),
        ("src/cfg.rs", module(&["src"])),
        // Another program beside each of these may declare it as a module.
        ("tests/flat.rs", module(&["tests"])),
        ("src/bin/helper.rs", module(&["src", "bin"])),
    ] {
        assert_eq!(above(path), expected, "{path}");
    }
}
