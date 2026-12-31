use crate::sample::read;
use crate::{FaultKind, LinkKind, Value};

fn words(words: &[&str]) -> Value {
    Value::Words(words.iter().map(|&word| word.to_owned()).collect())
}

#[test]
fn metadata_say_words_and_lists_of_words_and_keep_the_text_of_the_rest() {
    let list = "tags: [a, b]\n";
    let lines = "tags:\n  - a\n  - b\n";
    let deep = "tags: { a: 1 }\n";
    for (yaml, value) in [
        (list, words(&["a", "b"])),
        (lines, words(&["a", "b"])),
        (deep, Value::Raw),
        ("tags: 'a: b'\n", Value::Word("a: b".to_owned())),
        ("tags:\n", Value::Word(String::new())),
    ] {
        let text = format!("---\nназва: кава\n{yaml}status: done\n---\n# Title\n");
        let front = read(&text).front.unwrap();
        assert_eq!(front.value("tags"), Some(&value), "{yaml}");
        assert_eq!(front.entries[1].span.of(&text), yaml);
        assert_eq!(front.value("status"), Some(&Value::Word("done".to_owned())));
    }
}

#[test]
fn a_link_in_metadata_is_one_with_quotes_and_without() {
    for line in [
        "status: superseded by [[Next]]",
        "status: [[Next]]",
        "status: \"[[Next]]\"",
        "status:\n  - '[[Next|next one]]'",
    ] {
        let text = format!("---\n{line}\n---\nText\n");
        let links = read(&text).links;
        assert_eq!(links.len(), 1, "{line}");
        assert_eq!(
            (links[0].kind, links[0].target.as_str()),
            (LinkKind::Property, "Next")
        );
        assert_eq!(links[0].target_span.of(&text), "Next");
    }
}

#[test]
fn metadata_that_cannot_be_read_are_a_fault_and_the_rest_is_read() {
    let long = format!("---\nnote: {}\n---\n# Title\n", "a".repeat(70_000));
    for (text, at, is_open) in [
        ("---\ndate: 2026-01-02\n# Title\n", "---\n", true),
        ("---\ndate: [1\n---\n# Title\n", "date: [1\n", false),
        ("---\n- a\n---\n# Title\n", "- a\n", false),
        ("---\n- a: 1\n---\n# Title\n", "- a: 1\n", false),
        (
            "---\na: 1\n...\n\nText.\n\n---\n# Title\n",
            "a: 1\n...\n\nText.\n\n",
            false,
        ),
        (&long, &long[4..long.len() - 12], false),
    ] {
        let note = read(text);
        let [fault] = note.faults.as_slice() else {
            panic!("{:?}", note.faults);
        };
        assert_eq!(fault.at.of(text), at);
        assert_eq!(matches!(fault.why, FaultKind::FrontOpen), is_open);
        assert_eq!(matches!(fault.why, FaultKind::FrontUnreadable(_)), !is_open);
        assert_eq!(note.sections.last().unwrap().title, "Title");
    }
}

#[test]
fn only_the_first_line_begins_metadata() {
    let text = "# One\n\n---\n\n## [[Two]]\n\n---\n\nText\n";
    let note = read(text);
    assert_eq!(
        (note.front, note.sections.len(), note.links.len()),
        (None, 2, 1)
    );

    for empty in [
        "---\n---\nText\n",
        "---\n# a remark\n---\nText\n",
        "\u{feff}---\r\n---\r\nText\r\n",
    ] {
        let note = read(empty);
        assert_eq!(note.front.unwrap().entries, []);
        assert_eq!((note.faults, note.paragraphs.len()), (vec![], 1));
    }
}
