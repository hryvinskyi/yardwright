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
    ] {
        let to = |link: &crate::Link| (link.target == "Old").then(|| to.to_owned());
        let changes = read(text).retargeted(to).unwrap();
        assert_eq!(replaced(text, &changes), becomes);
    }
    let text = "[[Old]] [[Other]]";
    let kept = read(text).retargeted(|link| (link.target == "Other").then(|| "New".to_owned()));
    assert_eq!(replaced(text, &kept.unwrap()), "[[Old]] [[New]]");
}

#[test]
fn a_name_that_a_link_cannot_say_is_refused_there_and_goes_into_one_that_can() {
    let to = |_: &crate::Link| Some("a#b|c".to_owned());
    let refused = read("[[Old]]").retargeted(to).unwrap_err();
    assert_eq!(refused.0, "a#b|c");
    let text = "[x](Old)";
    let changes = read(text).retargeted(to).unwrap();
    assert_eq!(told(&replaced(text, &changes)), ["markdown a#b|c | x"]);
}
