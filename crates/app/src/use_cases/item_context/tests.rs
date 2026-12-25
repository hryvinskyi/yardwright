use time::OffsetDateTime;

use yw_domain::ids::{ItemId, MemberId, NoteId};
use yw_domain::item::{Note, NoteText};

use super::*;

fn note(id: u64, text: &str) -> StoredNote {
    StoredNote {
        note: Note {
            id: NoteId(id),
            item: ItemId(1),
            text: NoteText::parse(text).unwrap(),
            by: MemberId(2),
            at: OffsetDateTime::UNIX_EPOCH,
            edited_at: None,
            publish: false,
            tracker_author: None,
        },
        source_key: None,
    }
}

fn kept(newest_first: &[&str], budget: usize) -> (Vec<u64>, usize) {
    let notes = newest_first
        .iter()
        .enumerate()
        .map(|(n, text)| note(n as u64, text))
        .collect();
    let (shown, left_out) = newest_within(notes, budget);
    (
        shown.iter().map(|stored| stored.note.id.get()).collect(),
        left_out,
    )
}

#[test]
fn the_newest_notes_are_kept_while_their_text_fits_the_budget_and_the_rest_are_counted() {
    let ten = "x".repeat(10);
    let wide = "é".repeat(30);
    let fifty = "y".repeat(50);
    type Case<'a> = (&'static str, Vec<&'a str>, usize, (Vec<u64>, usize));
    let cases: Vec<Case<'_>> = vec![
        ("no notes", vec![], 100, (vec![], 0)),
        ("all fit", vec![&ten, &ten], 100, (vec![0, 1], 0)),
        ("exactly the budget", vec![&ten, &ten], 20, (vec![0, 1], 0)),
        ("one byte over", vec![&ten, &ten, &ten], 29, (vec![0, 1], 1)),
        (
            "an older short note is not taken past a newer one that does not fit",
            vec![&ten, &fifty, &ten],
            30,
            (vec![0], 2),
        ),
        (
            "measured in bytes, not characters",
            vec![&wide],
            40,
            (vec![], 1),
        ),
    ];
    for (case, notes, budget, expected) in cases {
        assert_eq!(kept(&notes, budget), expected, "{case}");
    }
}

#[test]
fn the_head_of_evidence_is_its_first_thousand_bytes_cut_before_a_character_it_would_split() {
    let ascii = "a".repeat(1_500);
    let at_boundary = format!("{}é", "a".repeat(999));
    let cases: Vec<(&str, &str, &str)> = vec![
        ("shorter", "checked", "checked"),
        ("exactly the limit", &ascii[..1_000], &ascii[..1_000]),
        ("longer", &ascii, &ascii[..1_000]),
        (
            "a character across the limit",
            &at_boundary,
            &at_boundary[..999],
        ),
    ];
    for (case, text, expected) in cases {
        assert_eq!(head(text), expected, "{case}");
    }
}
