use crate::CodeAddress::{self, File, InFile, Name, Symbol};
use crate::sample::read;
use crate::{Lines, Said};

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

fn file(path: &str) -> CodeAddress {
    File {
        path: path.to_owned(),
        lines: None,
    }
}

fn lines(path: &str, first: u32, last: u32) -> CodeAddress {
    File {
        path: path.to_owned(),
        lines: Some(Lines { first, last }),
    }
}

fn in_file(path: &str, symbol: &[&str]) -> CodeAddress {
    InFile {
        path: path.to_owned(),
        symbol: names(symbol),
    }
}

fn symbol(of: &[&str]) -> CodeAddress {
    Symbol(names(of))
}

fn name(name: &str) -> CodeAddress {
    Name(name.to_owned())
}

#[test]
fn code_in_backticks_is_an_address_by_its_form() {
    for (code, addresses) in [
        ("src/lib.rs", vec![file("src/lib.rs")]),
        ("docs/", vec![file("docs/")]),
        (
            "composer.json",
            vec![file("composer.json"), symbol(&["composer", "json"])],
        ),
        (".gitignore", vec![file(".gitignore")]),
        ("src/lib.rs:12", vec![lines("src/lib.rs", 12, 12)]),
        ("lib.rs:12-20", vec![lines("lib.rs", 12, 20)]),
        ("404.html", vec![file("404.html")]),
        ("v2.rs:12", vec![lines("v2.rs", 12, 12)]),
        ("list.test.js:3", vec![lines("list.test.js", 3, 3)]),
        (
            "src/lib.rs::Queue::run",
            vec![in_file("src/lib.rs", &["Queue", "run"])],
        ),
        ("Queue::run", vec![symbol(&["Queue", "run"])]),
        (
            "App\\Mail\\Sender",
            vec![symbol(&["App", "Mail", "Sender"])],
        ),
        ("\\App\\Mail", vec![symbol(&["App", "Mail"])]),
        ("Sender->send()", vec![symbol(&["Sender", "send"])]),
        ("Sender#send", vec![symbol(&["Sender", "send"])]),
        ("queue.run()", vec![symbol(&["queue", "run"])]),
        (
            "queue.run",
            vec![file("queue.run"), symbol(&["queue", "run"])],
        ),
        ("QueueRunner", vec![name("QueueRunner")]),
        ("fetchItems", vec![name("fetchItems")]),
        ("begin_for", vec![name("begin_for")]),
        ("HTTP", vec![name("HTTP")]),
        ("run()", vec![name("run")]),
    ] {
        let text = format!("Text of `{code}` here.");
        let mentions = read(&text).mentions;
        assert_eq!(mentions.len(), 1, "{code}");
        assert_eq!(mentions[0].said, Said::Code(addresses), "{code}");
        assert_eq!(mentions[0].span.of(&text), code);
    }
}

#[test]
fn code_of_another_form_is_no_address() {
    for code in [
        "npm run test",
        "true",
        "Title",
        "--flag",
        "-p",
        "https://example.com/a",
        "/v1/items",
        "~/.config",
        "localhost:8080",
        "src/**/*.rs",
        "{a,b}/c",
        "1.2.3",
        "v1.2.x",
        "1.0.RELEASE",
        "v2.0.0.rc1",
        "0.10.0-rc1",
        "1.5",
        "@scope/package",
        "src/lib.rs:0",
        "_",
        "...",
    ] {
        assert_eq!(
            read(&format!("Text of `{code}` here.")).mentions,
            [],
            "{code}"
        );
    }
}

#[test]
fn numbers_tags_and_commits_are_each_their_own() {
    let item = |repository: Option<&str>, number| Said::Item {
        repository: repository.map(str::to_owned),
        number,
    };
    let tag = |tag: &str| Said::Tag(tag.to_owned());
    for (text, said) in [
        ("Since #42.", vec![("#42", item(None, 42))]),
        (
            "(acme/widgets#42)",
            vec![("acme/widgets#42", item(Some("acme/widgets"), 42))],
        ),
        (
            "#тег, #a/b-c_1",
            vec![("#тег", tag("тег")), ("#a/b-c_1", tag("a/b-c_1"))],
        ),
        ("**#42a**", vec![("#42a", tag("42a"))]),
        (
            "#42/#43, a/b#7-#9",
            vec![
                ("#42", item(None, 42)),
                ("#43", item(None, 43)),
                ("a/b#7", item(Some("a/b"), 7)),
                ("#9", item(None, 9)),
            ],
        ),
        ("#a/#43 b-#43", vec![("#a", tag("a"))]),
        (
            "In `0a1b2c3`.",
            vec![("0a1b2c3", Said::Commit("0a1b2c3".to_owned()))],
        ),
        ("a#42 https://example.com/#a #0 # \\#a &#42; `#42`", vec![]),
        ("#0/ #/ #-", vec![]),
        ("#0/#1", vec![("#1", item(None, 1))]),
        ("~~#42 `src/lib.rs`~~ [[#a]]", vec![]),
        ("`0a1b2c` `defaced`", vec![]),
        ("```\n#42 src/lib.rs\n```", vec![]),
    ] {
        let mentions = read(text).mentions;
        let found: Vec<_> = mentions
            .iter()
            .map(|one| (one.span.of(text), one.said.clone()))
            .collect();
        assert_eq!(found, said, "{text}");
    }
}
