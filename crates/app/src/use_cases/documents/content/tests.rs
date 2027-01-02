use yw_notes::{ParagraphAt, ParagraphKind};

use super::super::testing::{fingerprint, paragraph};
use super::*;

const TEXT: &str = "# Plan\n\nSame\n\n## Steps\n\nSame\n\nOther\n\n## Steps\n\nLast\n";

fn replace(paragraph: ParagraphAt, text: &str) -> Edit {
    let text = text.to_owned();
    Edit::Replace { paragraph, text }
}

fn titles(titles: &[&str]) -> Vec<String> {
    titles.iter().map(|&title| title.to_owned()).collect()
}

fn shown(number: usize, headings: &[&str], text: &str) -> ShownParagraph {
    ShownParagraph {
        fingerprint: fingerprint(TEXT, number),
        headings: titles(headings),
        nth: 0,
        kind: ParagraphKind::Text,
        text: text.to_owned(),
    }
}

/// The paragraphs that a refusal shows, which its own words only count.
fn told(refused: &DocumentRefused) -> &[ShownParagraph] {
    match refused {
        DocumentRefused::ParagraphUnknown { there, .. }
        | DocumentRefused::ParagraphAmbiguous { there, .. } => &there.paragraphs,
        _ => &[],
    }
}

#[test]
fn a_refused_change_names_what_can_be_meant() {
    let good = || replace(paragraph(TEXT, 2), "Changed");
    let gone = ParagraphAt {
        fingerprint: fingerprint("Gone\n", 0),
        headings: Some(titles(&["Plan"])),
        nth: None,
    };
    let under = |headings: &[&str], text: &str| Edit::Under {
        headings: titles(headings),
        text: text.to_owned(),
    };
    let edit = 1;
    for (second, refused) in [
        (
            replace(gone, "Changed"),
            DocumentRefused::ParagraphUnknown {
                edit,
                there: ShownParagraphs {
                    paragraphs: vec![shown(0, &["Plan"], "Same")],
                    left_out: 0,
                },
            },
        ),
        (
            replace(paragraph(TEXT, 0), "Changed"),
            DocumentRefused::ParagraphAmbiguous {
                edit,
                there: ShownParagraphs {
                    paragraphs: vec![
                        shown(0, &["Plan"], "Same"),
                        shown(1, &["Plan", "Steps"], "Same"),
                    ],
                    left_out: 0,
                },
            },
        ),
        (
            under(&["Goals"], "Text"),
            DocumentRefused::HeadingUnknown { edit },
        ),
        (
            under(&["Steps"], "Text"),
            DocumentRefused::HeadingAmbiguous {
                edit,
                headings: vec![titles(&["Plan", "Steps"]); 2],
            },
        ),
        (under(&["Plan"], " \n"), DocumentRefused::EditEmpty { edit }),
        (good(), DocumentRefused::EditTwice { edit }),
        (under(&["Plan"], "```\nopen"), DocumentRefused::EditSpills),
    ] {
        let made = by_paragraphs(TEXT, vec![good(), second]).unwrap_err();
        assert_eq!(made, refused, "{:?} {:?}", told(&made), told(&refused));
    }
}

#[test]
fn a_refusal_shows_no_more_paragraphs_than_an_answer_holds() {
    let short: String = (0..60).map(|n| format!("Paragraph {n}\n\n")).collect();
    let long = format!("{}\n\n", "long ".repeat(8_000)).repeat(3);
    let longer = format!("{}\n\nShort\n", "long ".repeat(20_000));
    let titled = format!("# {}\n\nOne\n\nTwo\n", "long ".repeat(8_000));
    for (text, there, left) in [
        (short, 50, 10),
        (long, 1, 2),
        (longer, 1, 1),
        (titled, 1, 1),
    ] {
        let gone = replace(paragraph("Gone\n", 0), "Changed");
        let refused = by_paragraphs(&text, vec![gone]).unwrap_err();
        let DocumentRefused::ParagraphUnknown { there: shown, .. } = refused else {
            panic!("another refusal: {refused:?}");
        };
        assert_eq!((shown.paragraphs.len(), shown.left_out), (there, left));
    }
}
