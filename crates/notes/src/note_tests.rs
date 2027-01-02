use crate::sample::read;
use crate::{Note, ParagraphKind};

const DOCUMENT: &str = "\
---
date: 2026-01-02
---
Before all headings.

# One

- first
  - below it

  and more
- second

## Two

| a | b |
|---|---|
| 1 | 2 |

> said by
> another

```sh
run
```
***
[label]: file.md

# One

None.

[^1]: A note.

<div>
html
</div>
";

fn paragraphs<'t>(note: &Note, text: &'t str) -> Vec<(ParagraphKind, String, &'t str)> {
    let paragraph = note.paragraphs.iter().map(|paragraph| {
        let path = note.path(paragraph.section).join(" / ");
        (paragraph.kind, path, paragraph.span.of(text))
    });
    paragraph.collect()
}

#[test]
fn a_document_is_paragraphs_under_their_headings() {
    let note = read(DOCUMENT);
    let one = || "One".to_owned();
    let two = || "One / Two".to_owned();
    assert_eq!(
        paragraphs(&note, DOCUMENT),
        [
            (ParagraphKind::Text, String::new(), "Before all headings."),
            (
                ParagraphKind::Item,
                one(),
                "- first\n  - below it\n\n  and more"
            ),
            (ParagraphKind::Item, one(), "- second"),
            (
                ParagraphKind::Table,
                two(),
                "| a | b |\n|---|---|\n| 1 | 2 |"
            ),
            (ParagraphKind::Quote, two(), "> said by\n> another"),
            (ParagraphKind::Code, two(), "```sh\nrun\n```"),
            (ParagraphKind::Text, one(), "None."),
            (ParagraphKind::Footnote, one(), "[^1]: A note."),
            (ParagraphKind::Html, one(), "<div>\nhtml\n</div>"),
        ]
    );
    let ends: Vec<_> = note
        .sections
        .iter()
        .map(|one| one.span.of(DOCUMENT))
        .collect();
    assert!(ends[0].starts_with("# One\n\n- first") && ends[0].ends_with("[label]: file.md\n\n"));
    assert!(ends[1].starts_with("## Two") && ends[1].ends_with("[label]: file.md\n\n"));
    assert!(ends[2].starts_with("# One\n\nNone.") && ends[2].ends_with("</div>\n"));
}

#[test]
fn paragraphs_that_say_the_same_under_the_same_headings_are_told_by_their_number() {
    let text = "# A\n\nNone.\n\nNone.\n\n# B\n\nNone.\n\n# A\n\nNone.\n";
    let note = read(text);
    assert!(
        note.paragraphs
            .windows(2)
            .all(|two| two[0].fingerprint == two[1].fingerprint)
    );
    let numbers: Vec<_> = note.paragraphs.iter().map(|one| one.nth).collect();
    assert_eq!(numbers, [0, 1, 0, 2]);
}

#[test]
fn a_fingerprint_is_of_what_a_paragraph_says_and_not_of_how_its_lines_stand() {
    let print = |text: &str| {
        let note = read(text);
        assert_eq!(note.paragraphs.len(), 1, "{text}");
        note.paragraphs[0].fingerprint
    };
    for (one, other, is_same) in [
        ("some words\nand  more", "some\nwords and more\r\n", true),
        ("some words", "some words ^label", true),
        ("some words", "some word", false),
        ("some words", "Some words", false),
        ("> said by\n> another", "> said\nby another", true),
        ("> said by", "said by", true),
        (
            "| a | b |\n|---|---|\n| 1 | 2 |",
            "|a|b|\n|:-|-----|\n|  1  |  2|",
            true,
        ),
        (
            "| a | b |\n|---|---|\n| 1 | 2 |",
            "| a | b |\n|---|---|\n| 1 2 | |",
            false,
        ),
        ("- a\n  - b", "* a\n    * b", true),
        ("- a\n  - b", "- a b", false),
        ("```\na:\n  b\n```", "```\r\na:\r\n  b\r\n```", true),
        ("```\na:\n  b\n```", "```\na:\nb\n```", false),
        ("```sh\na\n```", "```py\na\n```", false),
        ("> ```\n> a  b\n> ```", "> ```\n> a b\n> ```", false),
        ("| a |\n|---|\n| b |", "| a |\n|---|\n| b |\n^label", true),
        (
            "- s\n  ```\n  x\n  ```\n  b\n  ```\n  y\n  ```",
            "- s\n  ~~~\n  x\n  ```\n  b\n  ```\n  y\n  ~~~",
            false,
        ),
    ] {
        assert_eq!(print(one) == print(other), is_same, "{one:?} and {other:?}");
    }
}

#[test]
fn a_label_names_the_block_it_ends_or_stands_below() {
    for (text, names) in [
        ("Some words ^one", "Some words ^one"),
        ("Some words\n^one", "Some words\n^one"),
        ("- a\n- b ^one", "- b ^one"),
        ("- a\n  - b ^one\n- c", "- b ^one"),
        ("- a\n- b\n\n^one", "- a\n- b"),
        ("| a |\n|---|\n| b |\n\n^one", "| a |\n|---|\n| b |"),
        ("| a |\n|---|\n| b |\n^one", "| a |\n|---|\n| b |"),
        ("> said\n\n^one\n\nMore", "> said"),
        ("```\na\n```\n^one", "```\na\n```"),
    ] {
        let note = read(text);
        let [label] = note.labels.as_slice() else {
            panic!("{:?} of {text:?}", note.labels);
        };
        assert_eq!(
            (label.name.as_str(), label.names.of(text)),
            ("one", names),
            "{text}"
        );
        let own = note
            .paragraphs
            .iter()
            .filter(|one| one.span.of(text) == "^one");
        assert_eq!(own.count(), 0, "{text}");
    }
    for text in ["2^10", "a ^b c", "`a ^b`", "a^b"] {
        assert_eq!(read(text).labels, [], "{text}");
    }
}

#[test]
fn a_link_leads_to_a_heading_by_its_words() {
    let note = read("# Plan\n\n## First step: `go`!\n\n## Other\n\n### Notes\n\nSaid. ^one\n");
    for (headings, label, is_there) in [
        (&["Plan"][..], None, true),
        (&["first step go"], None, true),
        (&["first-step-go"], None, true),
        (&["first-step-go-1"], None, true),
        (&["Plan", "Notes"], None, true),
        (&["Other", "Notes"], None, true),
        (&["First step: `go`!", "Notes"], None, false),
        (&["First"], None, false),
        (&[], Some("ONE"), true),
        (&[], Some("two"), false),
    ] {
        let headings: Vec<String> = headings.iter().map(|title| (*title).to_owned()).collect();
        assert_eq!(
            note.has_place(&headings, label),
            is_there,
            "{headings:?} {label:?}"
        );
    }
}
