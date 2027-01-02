use yw_domain::document::{Place, Standing};

use super::super::testing::path;
use super::*;

/// The documents that lie at these paths, or have left them.
fn directory(places: &[(u64, &str, Standing)]) -> Directory {
    let places = places.iter().map(|(document, text, standing)| Place {
        document: DocumentId(*document),
        path: path(text),
        standing: *standing,
    });
    Directory::new(places)
}

#[test]
fn every_kind_of_link_gets_the_new_name_and_nothing_else_changes() {
    use Standing::{Before, Here, Leaving};
    let directory = directory(&[
        (1, "Notes/Fees.md", Here),
        (1, "Notes/Charges.md", Leaving),
        (1, "Prices.md", Before),
        (2, "Index.md", Here),
        (3, "Notes/Other.md", Here),
    ]);
    let text = "---\nsee: \"[[Charges]]\"\ntags: [Charges]\n---\n\
        # Charges\n\n[[Charges]], [[Notes/Charges#Late fees|the charges]] and [these](Notes/Charges.md#late).\n\
        ![[Prices]] [[Other]] [[Nobody]] `[[Charges]]`\n\n[one]\n\n[one]: Notes/Charges.md \"Charges\"\n";
    let new = "---\nsee: \"[[Fees]]\"\ntags: [Charges]\n---\n\
        # Charges\n\n[[Fees]], [[Notes/Fees#Late fees|the charges]] and [these](Notes/Fees.md#late).\n\
        ![[Fees]] [[Other]] [[Nobody]] `[[Charges]]`\n\n[one]\n\n[one]: Notes/Fees.md \"Charges\"\n";
    let index = path("Index.md");

    let made = relinked(text, Journey::over(&directory, &index, &index));

    assert_eq!(replaced(text, &made.changes), new);
    let charges = (DocumentId(1), path("Notes/Charges.md"));
    let prices = (DocumentId(1), path("Prices.md"));
    assert_eq!(made.retold, BTreeSet::from([charges, prices]));
    assert_eq!(made.left, BTreeSet::new());
    let again = relinked(new, Journey::over(&directory, &index, &index));
    assert_eq!(again, Relinked::default());
}

#[test]
fn a_link_that_cannot_say_the_new_name_stays_and_is_named() {
    use Standing::{Here, Leaving};
    let directory = directory(&[
        (1, "@new.md", Here),
        (1, "Old.md", Leaving),
        (2, "Index.md", Here),
    ]);
    let index = path("Index.md");
    let text = "---\nby: [[Old]]\n---\n[[Old]]\n";
    let made = relinked(text, Journey::over(&directory, &index, &index));
    let said = replaced(text, &made.changes);
    assert_eq!(said, "---\nby: [[Old]]\n---\n[[@new]]\n");
    let old = BTreeSet::from([(DocumentId(1), path("Old.md"))]);
    assert_eq!((made.retold, made.left), (old.clone(), old));
}
