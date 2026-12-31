use std::slice::from_ref;

use super::*;
use crate::sample::{MARKS, read};

/// The paragraph of `text` that has these words.
fn at(text: &str, words: &str) -> ParagraphAt {
    let note = read(text);
    let mut found = note.paragraphs.iter().filter(|paragraph| {
        let said = paragraph.span.of(text);
        said.contains(words)
    });
    let paragraph = found.next().unwrap_or_else(|| panic!("{words} in {text}"));
    ParagraphAt {
        fingerprint: paragraph.fingerprint,
        headings: None,
        nth: None,
    }
}

fn under(headings: &[&str], text: &str) -> Edit {
    Edit::Under {
        headings: headings.iter().map(ToString::to_string).collect(),
        text: text.to_owned(),
    }
}

/// What the document says after the edits, which have to stay between the other lines.
fn after(text: &str, edits: &[Edit]) -> Result<String, EditRefused> {
    let changes = edited(&MARKS, text, edits)?;
    let new = replaced(text, &changes);
    read(&new);
    Ok(new)
}

const PLAN: &str = "\
---
kind: plan
---
Intro.

# Fees

First.

Second.
- one
- two

^list

## Late

Third.

# End
";

#[test]
fn a_text_comes_in_place_of_a_paragraph() {
    for (words, new, expected) in [
        (
            "First.",
            "\nAnother\nfirst.\n\n",
            PLAN.replace("First.", "Another\nfirst."),
        ),
        ("one", "- 1\n- 1.5", PLAN.replace("- one", "- 1\n- 1.5")),
        (
            "Third.",
            "Third.\n\nAnd a half.",
            PLAN.replace("Third.", "Third.\n\nAnd a half."),
        ),
    ] {
        let edit = Edit::Replace {
            paragraph: at(PLAN, words),
            text: new.to_owned(),
        };
        assert_eq!(after(PLAN, &[edit]).as_ref(), Ok(&expected), "{words}");
    }
}

#[test]
fn a_paragraph_goes_with_the_empty_lines_that_only_it_needed() {
    for (text, words, expected) in [
        ("a\n\nb\n\nc\n", "a", "b\n\nc\n"),
        ("a\n\nb\n\nc\n", "b", "a\n\nc\n"),
        ("a\n\nb\n\nc\n", "c", "a\n\nb\n"),
        ("a\n\nb\n\n", "b", "a\n\n"),
        ("a", "a", ""),
        ("---\nk: 1\n---\na\n", "a", "---\nk: 1\n---\n"),
        ("- a\n- b\n- c\n", "b", "- a\n- c\n"),
        ("a\n- b\n- c\n", "b", "a\n\n- c\n"),
        // The texts around it would be one without a line between them.
        ("a\n```\nb\n```\nc\n", "b", "a\n\nc\n"),
        // A name on a line of its own goes with the last that it names.
        ("a\n\n- b\n\n^name\n\nc\n", "b", "a\n\nc\n"),
        (
            "a\n\n- b\n- d\n\n^name\n\nc\n",
            "d",
            "a\n\n- b\n\n^name\n\nc\n",
        ),
    ] {
        let edit = Edit::Remove {
            paragraph: at(text, words),
        };
        let new = after(text, &[edit]);
        assert_eq!(new.as_deref(), Ok(expected), "{words} of {text:?}");
    }
}

#[test]
fn a_text_comes_below_a_paragraph_and_its_name() {
    for (text, words, new, expected) in [
        ("a\n\nb\n", "a", "new", "a\n\nnew\n\nb\n"),
        ("a\n\nb\n", "b", "new", "a\n\nb\n\nnew\n"),
        ("a", "a", "new", "a\n\nnew\n"),
        (
            "a\n```\nb\n```\nc\n",
            "b",
            "new",
            "a\n```\nb\n```\n\nnew\n\nc\n",
        ),
        ("- a\n- b\n", "a", "- new", "- a\n- new\n- b\n"),
        (
            "- a\n- b\n\n^name\n",
            "b",
            "- new",
            "- a\n- b\n- new\n\n^name\n",
        ),
        (
            "- a\n- b\n\n^name\n\nc\n",
            "b",
            "new",
            "- a\n- b\n\n^name\n\nnew\n\nc\n",
        ),
    ] {
        let edit = Edit::After {
            paragraph: at(text, words),
            text: new.to_owned(),
        };
        let came = after(text, &[edit]);
        assert_eq!(came.as_deref(), Ok(expected), "{words} of {text:?}");
    }
}

#[test]
fn a_text_comes_at_the_end_of_what_stands_under_a_heading() {
    let (list, late) = ("- two\n\n^list\n", "Third.\n");
    for (headings, new, below) in [
        (&[][..], "New.", "Intro.\n"),
        (&["Fees"], "New.", list),
        (&["Fees", "Late"], "New.", late),
        (&["Late"], "New.", late),
        (&["End"], "New.", "# End\n"),
        // A section comes behind those that are there.
        (&["Fees"], "## New\n\nText.", late),
    ] {
        let expected = if below == "# End\n" {
            format!("{PLAN}\n{new}\n")
        } else {
            PLAN.replace(below, &format!("{below}\n{new}\n"))
        };
        let came = after(PLAN, &[under(headings, new)]);
        assert_eq!(came, Ok(expected), "{headings:?}: {new:?}");
    }
    let list = "# A\n- a\n\n# B\n";
    let came = after(list, &[under(&["A"], "- b\n")]);
    assert_eq!(came.as_deref(), Ok("# A\n- a\n- b\n\n# B\n"));
    assert_eq!(after("", &[under(&[], "New.")]).as_deref(), Ok("New.\n"));
}

#[test]
fn several_changes_are_all_of_the_text_as_it_was() {
    let text = "# A\n\na\n\nb\n\nc\n";
    let remove = |words| Edit::Remove {
        paragraph: at(text, words),
    };
    let put = |words, new: &str| Edit::After {
        paragraph: at(text, words),
        text: new.to_owned(),
    };
    for (edits, expected) in [
        (vec![remove("b"), remove("c")], "# A\n\na\n\n"),
        (
            vec![put("a", "1"), put("a", "2")],
            "# A\n\na\n\n1\n\n2\n\nb\n\nc\n",
        ),
        (
            vec![under(&["A"], "new"), remove("c")],
            "# A\n\na\n\nb\n\nnew\n",
        ),
        (
            vec![remove("a"), put("a", "new")],
            "# A\n\n\nnew\n\nb\n\nc\n",
        ),
    ] {
        let came = after(text, &edits);
        assert_eq!(came.as_deref(), Ok(expected), "{edits:?}");
    }
}

#[test]
fn a_paragraph_is_told_from_the_same_one_by_its_headings_and_its_number() {
    let text = "a\n\n# One\n\na\n\na\n\n# Two\n\na\n\n## One\n\nb\n";
    let named = |headings: Option<&[&str]>, nth| Edit::Remove {
        paragraph: ParagraphAt {
            headings: headings.map(|titles| titles.iter().map(ToString::to_string).collect()),
            nth,
            ..at(text, "a")
        },
    };
    let ambiguous = |paragraphs: &[usize]| EditRefused::ParagraphAmbiguous {
        edit: 0,
        paragraphs: paragraphs.to_vec(),
    };
    let unknown = |paragraphs: &[usize]| EditRefused::ParagraphUnknown {
        edit: 0,
        paragraphs: paragraphs.to_vec(),
    };
    for (edit, refused) in [
        (named(None, None), ambiguous(&[0, 1, 2, 3])),
        (named(Some(&["One"]), None), ambiguous(&[1, 2])),
        (named(Some(&["One"]), Some(2)), unknown(&[1, 2])),
        (named(Some(&["Two", "One"]), None), unknown(&[4])),
        (named(Some(&["Three"]), None), unknown(&[0, 1, 2, 3, 4])),
    ] {
        assert_eq!(after(text, from_ref(&edit)), Err(refused), "{edit:?}");
    }
    for (edit, expected) in [
        (named(Some(&[]), None), text.replacen("a\n\n", "", 1)),
        (
            named(Some(&["One"]), Some(1)),
            text.replace("a\n\na\n\n# Two", "a\n\n# Two"),
        ),
        (
            named(Some(&["Two"]), None),
            text.replace("a\n\n## One", "## One"),
        ),
    ] {
        assert_eq!(after(text, from_ref(&edit)), Ok(expected), "{edit:?}");
    }
}

#[test]
fn nothing_is_changed_when_one_change_cannot_be_made_or_would_change_more() {
    let good = under(&["Fees"], "New.");
    let replace = |words, text: &str| Edit::Replace {
        paragraph: at(PLAN, words),
        text: text.to_owned(),
    };
    let below = |words, text: &str| Edit::After {
        paragraph: at(PLAN, words),
        text: text.to_owned(),
    };
    for (edit, refused) in [
        (
            under(&["None"], "New."),
            EditRefused::HeadingUnknown { edit: 1 },
        ),
        (under(&["Fees"], " \n"), EditRefused::NoText { edit: 1 }),
        (below("First.", "```\ncode"), EditRefused::Spills),
        (
            below("First.", "<!-- made:start x -->"),
            EditRefused::Spills,
        ),
        (replace("First.", "<!-- open"), EditRefused::Spills),
    ] {
        assert_eq!(
            after(PLAN, &[good.clone(), edit.clone()]),
            Err(refused),
            "{edit:?}"
        );
    }
    let twice = [replace("First.", "1"), replace("First.", "2")];
    assert_eq!(after(PLAN, &twice), Err(EditRefused::Twice { edit: 1 }));
    let text = "# A\n\n# A\n";
    let refused = EditRefused::HeadingAmbiguous {
        edit: 0,
        sections: vec![0, 1],
    };
    assert_eq!(after(text, &[under(&["A"], "New.")]), Err(refused));
}

#[test]
fn a_fingerprint_is_read_as_it_is_shown() {
    let fingerprint = at(PLAN, "First.").fingerprint;
    let shown = fingerprint.to_string();
    assert_eq!(Fingerprint::parse(&shown), Some(fingerprint));
    for bad in [&shown[1..], &shown.to_uppercase(), &format!("{shown}0"), ""] {
        assert_eq!(Fingerprint::parse(bad), None, "{bad}");
    }
}

#[test]
fn an_edition_stands_in_the_place_of_another_one_as_a_piece_of_its_own() {
    for (text, place, edition, expected) in [
        ("- a\n- c\n", 4..4, "- b\n", "- a\n- b\n- c\n"),
        ("- a\n\n- c\n", 5..5, "- b\n", "- a\n\n- b\n\n- c\n"),
        ("A\n\nC", 3..3, "B\n", "A\n\nB\n\nC"),
        ("A\n\nC\n", 3..5, "B", "A\n\nB"),
        ("A\n\nC\n\nD\n", 3..5, "B", "A\n\nB\n\nD\n"),
        ("A\n\nC\n\nD\n", 3..5, "", "A\n\nD\n"),
    ] {
        let put = with_edition(&MARKS, text, Span::from(place), edition);
        assert_eq!(replaced(text, &[put]), expected, "{text:?} {edition:?}");
    }
}
