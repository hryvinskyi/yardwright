//! What a branch affects, in the window of an item.

pub const TEXTS: &[(&str, &str)] = &[
    ("in {repository}", "у {repository}"),
    ("from {path}", "з {path}"),
    (
        "may be the same as {name} in {path}",
        "можливо, те саме, що {name} у {path}",
    ),
    ("not needed", "не потрібен"),
    ("no version stated", "версію не вказано"),
    (
        "{program}, from files that are not the revision's",
        "{program}, з файлів, які не належать цій ревізії",
    ),
];
