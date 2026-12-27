//! What the work is called in words that everybody who can read the repository may read.

use yw_domain::ids::ItemId;

use crate::{work_subject, work_title};

#[test]
fn work_is_named_by_its_implementer_in_words_everybody_may_read() {
    let item = "Refunds of zero are charged a fee";
    for (said, title) in [
        ("Skip refunds of zero", "Skip refunds of zero"),
        ("", item),
        ("Closes #12", item),
        ("Skip zero in (/home/bob/refund.rs)", item),
        ("Skip zero in `~/refund.rs`", item),
        ("修复/home/alice/refund.rs", item),
        (
            "Read src/home/alice/refund.rs",
            "Read src/home/alice/refund.rs",
        ),
        ("\u{200b}/home/bob/refund.rs", item),
        ("\u{200b}", item),
    ] {
        assert_eq!(work_title(said, item, &["/home/alice"]), title, "{said}");
    }
}

#[test]
fn a_commit_is_named_by_its_item_in_one_short_line() {
    let long = "Charge the late fee once for every overdue invoice of a customer who pays by card";
    for (title, subject) in [
        (Some("Skip refunds of zero"), "Skip refunds of zero"),
        (
            Some(long),
            "Charge the late fee once for every overdue invoice of a customer who",
        ),
        (Some("Tell @bob of a@b.example"), "Tell bob of a@b.example"),
        (Some("Tell é@bob"), "Tell ébob"),
        (Some("Closes #12"), "Work item 42"),
        (Some("Clo\u{200b}ses #12"), "Work item 42"),
        (None, "Work item 42"),
    ] {
        assert_eq!(work_subject(ItemId(42), title), subject);
    }
}
