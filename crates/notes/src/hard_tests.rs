//! Texts that take a careless reader for ever.

use std::time::{Duration, Instant};

use crate::sample::{MARKS, read};
use crate::{merged, paired, regenerated};

const LENGTH: usize = 1024 * 1024;

/// What takes the square of a text's length takes minutes; how fast the machine is makes no such difference.
const LIMIT: Duration = Duration::from_secs(10);

fn full(of: &str) -> String {
    of.repeat(LENGTH / of.len())
}

#[test]
fn a_text_of_a_mebibyte_is_read_in_time_whatever_it_is() {
    let ticks: String = (1..1400).map(|length| "`".repeat(length) + " ").collect();
    let nested_lines = format!("{}{}", "- ".repeat(2000), "\n".repeat(LENGTH / 2));
    let columns = format!(
        "{}\n{}\n{}",
        "|a".repeat(4000),
        "|-".repeat(4000),
        "|b\n".repeat(LENGTH / 3)
    );
    let definitions: String = (0..LENGTH / 24)
        .map(|at| format!("[a{at}]: b\n\n[a{at}]\n\n"))
        .collect();
    let far = format!(
        "[a]:{}b\n\n{}",
        " ".repeat(LENGTH / 2),
        "[a] ".repeat(LENGTH / 8)
    );
    let labels_above_nothing = format!(
        "- a\n\n{}{}",
        "  a ^b\n\n".repeat(LENGTH / 16),
        "\n".repeat(LENGTH / 2)
    );
    let equal: String = "# A\n\nb\n\n".repeat(LENGTH / 8);
    let texts = [
        ("[", full("[")),
        ("[[", full("[[")),
        ("[[a", full("[[a")),
        ("![[", full("![[")),
        ("![](", full("![](")),
        ("[a](", full("[a](")),
        ("[a](b", full("[a](b")),
        (">", full(">")),
        ("> lines", full("> a\n")),
        ("*", full("*")),
        ("* a", full("*a ")),
        ("_", full("_a")),
        ("~~", full("~~a ")),
        ("ticks", ticks),
        ("ticks one by one", full("`a")),
        ("- - -", nested_lines),
        ("items", full("- a\n")),
        ("headings", full("# a\n")),
        ("deeper headings", full("# a\n## b\n### c\n")),
        ("columns", columns),
        ("---", full("---\n")),
        ("<!--", full("<!--")),
        ("<a", full("<a ")),
        ("marks", full("<!-- made:start a -->\n\n")),
        ("html that never ends", full("<p><pre>\n\n")),
        ("html that ends far below", full("<p><pre>\n\n") + "</pre>"),
        (
            "html that ends further on",
            full("<p><pre>\n\n<!--</pre>\n\n--><p>\n\n"),
        ),
        (
            "regions",
            (0..LENGTH / 50)
                .map(|at| format!("<!-- made:start {at} -->\n<!-- made:end -->\n\n"))
                .collect(),
        ),
        ("definitions", definitions),
        ("a definition far from its target", far),
        ("links with a character by its name", full("[](&#97;) ")),
        ("equal", equal),
        ("#", full(" #a")),
        ("numbers", full("a/b#1 ")),
        ("a/a", full("a/")),
        ("labels", full("a ^b\n\n")),
        ("labels and empty lines", labels_above_nothing),
        ("lines that end as they once did", full("a\r\r")),
        ("one line", full("a")),
        (
            "one metadata",
            format!("---\n{}\n---\n", full("a: [[b]]\n")),
        ),
    ];
    for (name, text) in texts {
        let begun = Instant::now();
        read(&text);
        let took = begun.elapsed();
        assert!(took < LIMIT, "{name} took {took:?}");
    }
}

#[test]
fn two_texts_of_a_mebibyte_with_nothing_in_common_are_compared_in_time() {
    let lines = |word: &str, end: &str| -> String {
        (0..LENGTH / 16)
            .map(|at| format!("{word} {at}{end}"))
            .collect()
    };
    for end in ["\n", "\n\n"] {
        let (base, current, other) = (lines("a", end), lines("b", end), lines("c", end));
        let begun = Instant::now();
        assert!(!merged(&MARKS, &base, &current, &other).conflicts.is_empty());
        paired((&base, &read(&base)), (&other, &read(&other)));
        let took = begun.elapsed();
        assert!(took < LIMIT, "{took:?}");
    }
    let (words, word) = (full("zz\n\n"), full("a "));
    let begun = Instant::now();
    paired((&words, &read(&words)), (&word, &read(&word)));
    assert!(begun.elapsed() < LIMIT, "{:?}", begun.elapsed());
    let metadata = format!(
        "---\n{}---\n",
        "- '[[a]]'\n".repeat(6000).replacen("- ", "a:\n- ", 1)
    );
    let begun = Instant::now();
    let renamed = read(&metadata)
        .retargeted(&metadata, |_| Some("b".to_owned()))
        .changes
        .len();
    assert_eq!(renamed, 6000);
    assert!(begun.elapsed() < LIMIT, "{:?}", begun.elapsed());
    let unquoted = metadata.replace('\'', "");
    let begun = Instant::now();
    let note = read(&unquoted);
    let left = note.retargeted(&unquoted, |_| Some("{b".to_owned())).left;
    assert_eq!(left.len(), 6000);
    assert!(begun.elapsed() < LIMIT, "{:?}", begun.elapsed());
    let blank = "\n".repeat(LENGTH);
    let begun = Instant::now();
    merged(&MARKS, &blank, &full("a\n"), &blank[1..]);
    let region = format!("<!-- made:start a -->\n<!-- made:end -->\n{blank}");
    regenerated(&region, &MARKS, "a", &full("- a\n")).unwrap();
    assert!(begun.elapsed() < LIMIT, "{:?}", begun.elapsed());
}
