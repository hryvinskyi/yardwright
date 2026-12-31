use super::*;

#[test]
fn a_text_is_kept_with_one_kind_of_line_ends_and_stays_as_it_is_when_it_is_sent_again() {
    for (sent, kept) in [
        ("a\nb", "a\nb"),
        ("a\r\nb\r\n", "a\nb\n"),
        ("\u{feff}a\n", "a\n"),
        ("a\r\r\n\nb\r", "a\n\nb\r"),
        // One that ends no line is a sign like any other.
        ("a\rb\n", "a\rb\n"),
        ("", ""),
    ] {
        let (straight, was_straightened) = straightened(sent.to_owned());
        assert_eq!((straight.as_str(), was_straightened), (kept, sent != kept));
        assert_eq!(straightened(straight), (kept.to_owned(), false));
    }
}

#[test]
fn more_than_half_of_the_paragraphs_and_four_at_least_are_much() {
    for (gone, had, is_much) in [
        (3, 3, false),
        (4, 4, true),
        (4, 7, true),
        (4, 8, false),
        (5, 8, true),
        (0, 0, false),
    ] {
        assert_eq!(loses_much(gone, had), is_much, "{gone} of {had}");
    }
}
