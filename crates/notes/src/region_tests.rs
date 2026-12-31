use crate::sample::{MARKS, read};
use crate::{FaultKind, Marks, RegionRefused, regenerated, replaced};

const TEXT: &str = "\
# Title

<!-- made:start facts -->
- old
<!-- made:end -->

Text.
";

#[test]
fn a_generated_region_has_its_kind_and_the_lines_between_its_marks() {
    let note = read(TEXT);
    let [region] = note.regions.as_slice() else {
        panic!("{:?}", note.regions);
    };
    assert_eq!(
        (region.kind.as_str(), region.inside.of(TEXT)),
        ("facts", "- old\n")
    );
    assert_eq!(
        region.span.of(TEXT),
        "<!-- made:start facts -->\n- old\n<!-- made:end -->"
    );
    assert_eq!(note.paragraphs.len(), 2);

    let other = Marks {
        begins: "start",
        ends: "end",
    };
    let unnamed = "<!-- start -->\n<!-- end -->\n";
    let change = regenerated(unnamed, &other, "", "new").unwrap();
    assert_eq!(
        replaced(unnamed, &[change]),
        "<!-- start -->\nnew\n<!-- end -->\n"
    );
}

#[test]
fn a_mark_in_code_or_in_prose_is_an_example() {
    for text in [
        "Write `<!-- made:start facts -->` there.",
        "Write <!-- made:start facts --> there.",
        "```\n<!-- made:start facts -->\n```",
        "    <!-- made:start facts -->",
        "> <!-- made:start facts -->",
        "- <!-- made:start facts -->",
        "<!-- made:started facts -->",
        "<!-- made:start\nfacts -->",
        "<script>\n<!-- made:end -->\n</script>",
        "<details>\n<pre>\n<!-- made:end -->\n</pre>\n</details>",
        "<div>\n<b>a</b> <PRE class=\"x\">\n<!-- made:end -->\n</div>",
        "<div>\n<!-- a\n<!-- made:end -->\n</div>",
        "<div>\n<?php\n<!-- made:end -->\n?>\n</div>",
        // An empty line ends the block, and not what is open in it.
        "<details>\n<pre>\n<!-- made:start facts -->\nold\n\n<!-- made:end -->\n</pre>\n</details>",
        "<div>\n<!-- a\n\n<!-- made:end -->\n</div>",
        "<div>\n<Pre>\n\n<!-- made:start a -->\n\n<div>\n<!-- made:end -->\n</div>\n\n</PRE>",
    ] {
        let note = read(text);
        assert_eq!((note.regions, note.faults), (vec![], vec![]), "{text}");
    }
}

#[test]
fn a_region_behind_html_that_ended_or_never_ends_is_one() {
    for above in [
        "<details>\n<pre>\na\n\n<!-- made:end -->\n\nb\n</pre>\n</details>",
        "<div>\n<pre>\n\n</pre> <!-- a\n\nb -->\n</div>",
        "<div>\n<pre>\na\n</div>",
        "<div>\n<pre>\n</div>\n\n<div>\n<pre>\n</div>",
    ] {
        let text = format!("{above}\n\n{TEXT}");
        let note = read(&text);
        let names: Vec<_> = note
            .regions
            .iter()
            .map(|region| region.kind.as_str())
            .collect();
        assert_eq!(
            (names, note.faults.clone()),
            (vec!["facts"], vec![]),
            "{above}"
        );
    }
}

#[test]
fn only_what_stands_between_sound_marks_is_replaced() {
    let new = regenerated(TEXT, &MARKS, "facts", "- new\n- newer").unwrap();
    assert_eq!(
        replaced(TEXT, &[new]),
        TEXT.replace("- old", "- new\n- newer")
    );
    let html = "<table>\n<!-- a remark -->\n</table>\n";
    let table = regenerated(TEXT, &MARKS, "facts", html).unwrap();
    let text = replaced(TEXT, &[table]);
    assert_eq!(text, TEXT.replace("- old\n", html));
    let again = regenerated(&text, &MARKS, "facts", "- old").unwrap();
    assert_eq!(replaced(&text, &[again]), TEXT);
    let empty = regenerated(TEXT, &MARKS, "facts", "").unwrap();
    assert_eq!(replaced(TEXT, &[empty]), TEXT.replace("- old\n", ""));
    let missing = regenerated(TEXT, &MARKS, "other", "");
    assert_eq!(missing, Err(RegionRefused::Missing("other".to_owned())));

    let start = "<!-- made:start facts -->\n";
    let end = "<!-- made:end -->\n";
    for (text, why) in [
        (format!("{start}a\n"), FaultKind::RegionOpen),
        (
            format!("{start}a\n\n{start}b\n\n{end}"),
            FaultKind::RegionNested,
        ),
        (format!("{start}{end}\n{end}"), FaultKind::RegionStray),
        (
            format!("{start}{end}\n{start}{end}"),
            FaultKind::RegionTwice("facts".to_owned()),
        ),
    ] {
        assert_eq!(read(&text).faults[0].why, why);
        assert_eq!(
            regenerated(&text, &MARKS, "facts", "b"),
            Err(RegionRefused::Unsound(why))
        );
    }
}

#[test]
fn a_new_text_that_would_not_stay_between_the_marks_is_refused() {
    for new in [
        "<!-- made:end -->",
        "<div>\n<!-- made:end -->\n</div>",
        "<!-- made:start more -->\n<!-- made:end -->",
        "```\nnever closed",
        "<!-- never closed",
    ] {
        let refused = regenerated(TEXT, &MARKS, "facts", new);
        assert_eq!(
            refused,
            Err(RegionRefused::Spills("facts".to_owned())),
            "{new}"
        );
    }
    let example = regenerated(TEXT, &MARKS, "facts", "```\n<!-- made:end -->\n```");
    assert!(example.is_ok());
}
