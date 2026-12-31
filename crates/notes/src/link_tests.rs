use crate::sample::read;
use crate::{LinkKind, replaced};

/// A link as `kind target # headings ^ label | shown`, a struck one in `~~`, an embedded one with `!`.
fn told(text: &str) -> Vec<String> {
    let told = read(text).links.into_iter().map(|link| {
        let kind = match link.kind {
            LinkKind::Wiki => "wiki",
            LinkKind::Property => "property",
            LinkKind::Markdown => "markdown",
        };
        let mut told = format!(
            "{kind} {}{}",
            if link.is_embed { "!" } else { "" },
            link.target
        );
        for heading in link.headings {
            told = format!("{told} # {heading}");
        }
        if let Some(label) = link.label {
            told = format!("{told} ^ {label}");
        }
        if let Some(shown) = link.shown {
            told = format!("{told} | {}", shown.of(text));
        }
        if link.is_struck {
            format!("~~{told}~~")
        } else {
            told
        }
    });
    told.collect()
}

#[test]
fn a_link_says_what_it_leads_to_the_place_there_and_what_it_shows() {
    for (text, link) in [
        ("See [[Name]].", "wiki Name"),
        ("[[ Name ]]", "wiki Name"),
        (
            "[[dir/Name#Part|shown *so*]]",
            "wiki dir/Name # Part | shown *so*",
        ),
        (
            "[[Name#Part#Smaller part]]",
            "wiki Name # Part # Smaller part",
        ),
        ("[[Name#^label]]", "wiki Name ^ label"),
        ("[[#Part]]", "wiki  # Part"),
        ("![[a picture.png|300]]", "wiki !a picture.png | 300"),
        ("| a |\n|---|\n| [[Name\\|shown]] |", "wiki Name | shown"),
        ("~~[[Name]]~~", "~~wiki Name~~"),
        ("**~[[Name]]~**", "wiki Name"),
        (
            "[shown `so`](dir/a%20file.md#part)",
            "markdown dir/a file.md # part | shown `so`",
        ),
        ("[shown](<a file.md>)", "markdown a file.md | shown"),
        ("[shown](a(b).md \"Title\")", "markdown a(b).md | shown"),
        ("![](picture.png)", "markdown !picture.png"),
        (
            "![](picture.png?raw=true#part)",
            "markdown !picture.png # part",
        ),
        ("[x](it&#39;s%3F.md)", "markdown it's?.md | x"),
        ("[x](a\u{a0}b.md)", "markdown a\u{a0}b.md | x"),
        ("[x](docs\\ \"Title\")", "markdown docs\\ | x"),
        ("[x]\n\n[x]: \u{3000}a.md\n", "markdown \u{3000}a.md | x"),
        (
            "---\nby: \"[[\\u041d\\x41\\/a|\\\"it\\\"]]\"\n---\n",
            "property НA/a | \\\"it\\\"",
        ),
        (
            "[shown][Label]\n\n[label]: file.md#part",
            "markdown file.md # part | shown",
        ),
        (
            "[label]\n\n[label]: <a file.md> 'Title'",
            "markdown a file.md | label",
        ),
    ] {
        assert_eq!(told(text), [link], "{text}");
    }
    let nested = told("[a ![b](b.png)](c.md)");
    assert_eq!(
        nested,
        ["markdown c.md | a ![b](b.png)", "markdown !b.png | b"]
    );
}

#[test]
fn what_leads_out_or_only_looks_like_a_link_is_none() {
    for text in [
        "[shown](https://example.com/a)",
        "[shown](mailto:alice@example.com)",
        "[shown](//example.com/a)",
        "<https://example.com>",
        "[shown][label]\n\n[label]: https://example.com",
        "[shown][nowhere]",
        "`[[Name]]`",
        "```\n[[Name]] [shown](file.md)\n```",
        "[[Na\nme]]",
        "\\[[Name]]",
        "[[]]",
    ] {
        assert_eq!(told(text), [""; 0], "{text}");
    }
}

#[test]
fn a_new_target_changes_the_target_alone() {
    for (text, to, becomes) in [
        (
            "[[Old#Part|Old]] and Old",
            "New",
            "[[New#Part|Old]] and Old",
        ),
        (
            "| a |\n|---|\n| [[Old\\|x]] |",
            "New",
            "| a |\n|---|\n| [[New\\|x]] |",
        ),
        ("~~![[Old]]~~", "dir/New", "~~![[dir/New]]~~"),
        (
            "---\nby: '[[Old|it]]'\n---\n",
            "It's",
            "---\nby: '[[It''s|it]]'\n---\n",
        ),
        (
            "---\nby: \"[[Old]]\"\n---\n",
            "a \"b\"",
            "---\nby: \"[[a \\\"b\\\"]]\"\n---\n",
        ),
        (
            "[x](Old#part \"Old\")",
            "a (new) one%",
            "[x](a%20%28new%29%20one%25#part \"Old\")",
        ),
        (
            "[x](<Old#part>)",
            "a (new) <one>",
            "[x](<a (new) %3Cone%3E#part>)",
        ),
        ("[x](Old)", "Нова.md", "[x](Нова.md)"),
        (
            "[x] [y][x]\n\n[x]: Old 'Old'\n",
            "New",
            "[x] [y][x]\n\n[x]: New 'Old'\n",
        ),
        ("[x](Old?raw=1#part)", "a?", "[x](a%3F?raw=1#part)"),
        ("[x](O&#108;d)", "New", "[x](New)"),
        ("> [x](\n> Old)", "New", "> [x](\n> New)"),
        (
            "> [x]\n>\n> [x]:\n> Old\n",
            "New",
            "> [x]\n>\n> [x]:\n> New\n",
        ),
        (
            "[a\\]: b]\n\n[a\\]: b]: Old\n",
            "New",
            "[a\\]: b]\n\n[a\\]: b]: New\n",
        ),
        ("[x](Old)", "ADR: a.md", "[x](ADR%3A%20a.md)"),
        ("[x](<Old>)", "a&amp;b: c", "[x](<a%26amp;b%3A c>)"),
        ("[x](Old)", "//host/`a`", "[x](%2F/host/%60a%60)"),
        (
            "| a |\n|---|\n| [x](Old) |",
            "a|b.md",
            "| a |\n|---|\n| [x](a%7Cb.md) |",
        ),
        (
            "---\nby: a, [[Old]]\n---\n",
            "@alice, bob",
            "---\nby: a, [[@alice, bob]]\n---\n",
        ),
        (
            "---\nby: \"[[Old]]\"\n---\n",
            "Plan: next",
            "---\nby: \"[[Plan: next]]\"\n---\n",
        ),
        (
            "---\n\"[[Old|it]]\": a\nsee [[Old]]: b\n---\n[[Old]]\n",
            "New",
            "---\n\"[[New|it]]\": a\nsee [[New]]: b\n---\n[[New]]\n",
        ),
    ] {
        let there = |link: &crate::Link| link.target == "Old";
        let count = read(text).links.iter().filter(|link| there(link)).count();
        let changes = read(text).retargeted(text, |link| there(link).then(|| to.to_owned()));
        assert_eq!(changes.left, Vec::new());
        let new = replaced(text, &changes.changes);
        assert_eq!(new, becomes);
        let links = read(&new).links;
        let renamed = links.iter().filter(|link| link.target == to);
        assert_eq!(
            (renamed.count(), links.len()),
            (count, read(text).links.len())
        );
    }
    let text = "[[Old]] [[Other]]";
    let kept = read(text).retargeted(text, |link| {
        (link.target == "Other").then(|| "New".to_owned())
    });
    assert_eq!(replaced(text, &kept.changes), "[[Old]] [[New]]");
}

#[test]
fn a_link_that_cannot_say_a_name_stays_and_the_others_get_it() {
    let head = "date: 2026-01-02\nof: [[Other]]\n";
    for (text, to, becomes) in [
        ("[[Old]] [x](Old)", "a#b|c", "[[Old]] [x](a%23b%7Cc)"),
        (
            "---\nstatus: superseded by [[Old]]\n---\n[[Old]]\n",
            "Plan: next",
            "---\nstatus: superseded by [[Old]]\n---\n[[Plan: next]]\n",
        ),
        (
            "---\nby: [[Old]]\nof: '[[Old]]'\n---\n",
            "@alice",
            "---\nby: [[Old]]\nof: '[[@alice]]'\n---\n",
        ),
        // Between other words the sign is one of them.
        (
            "---\nby: [[Old]]\nof: see [[Old]]\nto: [[Old]]\n---\n",
            "{a",
            "---\nby: [[Old]]\nof: see [[{a]]\nto: [[Old]]\n---\n",
        ),
        (
            "---\nsee [[Old]]: x\n---\n",
            "Plan: next",
            "---\nsee [[Old]]: x\n---\n",
        ),
    ] {
        let (text, becomes) = [text, becomes]
            .map(|text| text.replacen("---\n", &format!("---\n{head}"), 1))
            .into();
        let becomes = becomes.replace("[[Other]]", "[[New]]");
        let note = read(&text);
        let made = note.retargeted(&text, |link| {
            let new = if link.target == "Old" { to } else { "New" };
            Some(new.to_owned())
        });
        assert_eq!(replaced(&text, &made.changes), becomes);
        let stay = becomes.matches("[[Old]]").count();
        assert_eq!(made.left.len(), stay, "{text}");
        assert!(made.left.iter().all(|link| link.target == "Old"), "{text}");
    }
}
