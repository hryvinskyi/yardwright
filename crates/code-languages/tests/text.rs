//! What is told of a file that no adapter reads.
#![cfg(test)]

use std::fmt::Write as _;

use yw_code_languages::{Languages, is_program};
use yw_code_model::facts::{FileFacts, MOST_FACTS};
use yw_code_model::gaps::{GapReason, StopReason};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::reader::Budget;

struct Until(Option<StopReason>);

impl Budget for Until {
    fn stop(&self) -> Option<StopReason> {
        self.0
    }
}

/// What is told of a file of settings.
fn read(text: &[u8], stop: Option<StopReason>) -> FileFacts {
    let languages = Languages::standard();
    let path = RelativePath::parse("config/services.yaml").unwrap();
    let facts = languages.text().extract(&path, text, &Until(stop)).unwrap();
    facts.check().unwrap();
    facts
}

fn reasons(facts: &FileFacts) -> Vec<GapReason> {
    facts.gaps.iter().map(|gap| gap.reason).collect()
}

#[test]
fn a_text_tells_the_names_in_it_and_nothing_else() {
    for (text, words) in [
        (&b"App\\Mail\\Sender"[..], &["App", "Mail", "Sender"][..]),
        (b"mail.sender", &["mail", "sender"]),
        (b"send-mail", &["mail", "send"]),
        (b"send_mail2", &["send_mail2"]),
        // No name begins with a digit.
        (b"port: 8080", &["port"]),
        // Some languages have the sign in the name and others put it before the name.
        (b"{$store}", &["$store", "store"]),
        ("gr\u{f6}\u{df}e".as_bytes(), &["gr\u{f6}\u{df}e"]),
        // The bytes between are of an older encoding.
        (b"\"\xfc\" Sender", &["Sender"]),
        // What a name says of its value changes nothing.
        (b"password: hunterTwo", &["hunterTwo", "password"]),
        (b"", &[]),
    ] {
        let facts = read(text, None);
        assert_eq!(facts.words, words, "{text:?}");
        assert_eq!(reasons(&facts), []);
        assert_eq!(facts.language, Language::text());
    }
}

#[test]
fn only_the_ending_of_a_programming_language_makes_a_file_a_program() {
    // A component holds code beside its page.
    for name in ["mail.go", "mail.CPP", "id_map.rs", "Credentials.vue"] {
        assert!(is_program(name), "{name}");
    }
    let others = [
        // Templates and pages, whatever they are a template of.
        "secrets.yml.erb",
        "mail.ejs",
        "mail.haml",
        "mail.hbs",
        "mail.heex",
        "mail.liquid",
        "mail.mustache",
        "mail.pug",
        "mail.slim",
        "mail.twig",
        "mail.asp",
        "mail.aspx",
        "mail.cshtml",
        "mail.jsp",
        "mail.razor",
        "mail.htm",
        "credentials.html",
        // Styles.
        "mail.css",
        "mail.less",
        "mail.sass",
        "mail.scss",
        "mail.styl",
        // Schemas.
        "mail.gql",
        "mail.graphql",
        "mail.graphqls",
        "mail.prisma",
        "mail.proto",
        "mail.thrift",
        // Settings, and a name that is no ending.
        "mail.yaml",
        "go",
    ];
    let taken: Vec<&str> = others.into_iter().filter(|name| is_program(name)).collect();
    assert_eq!(taken, [""; 0]);
}

#[test]
fn data_is_told_by_a_zero_byte_near_its_beginning() {
    for (before, is_data) in [(7_999, true), (8_000, false)] {
        let mut bytes = vec![b' '; before];
        bytes.extend(b"\0 Sender");
        let facts = read(&bytes, None);
        assert_eq!(facts.words.is_empty(), is_data, "{before}");
    }
}

#[test]
fn a_text_of_which_a_part_is_not_told_says_so() {
    let mut many = String::new();
    for number in 0..=MOST_FACTS {
        writeln!(many, "n{number}").unwrap();
    }
    let facts = read(many.as_bytes(), None);
    assert_eq!(facts.words.len(), MOST_FACTS);
    assert_eq!(reasons(&facts), [GapReason::TooManyFacts]);

    let large = read(&vec![b'a'; 2 * 1024 * 1024 + 1], None);
    assert_eq!(large.words, [""; 0]);
    assert_eq!(reasons(&large), [GapReason::FileTooLarge]);

    let stopped = read(b"Sender", Some(StopReason::Time));
    assert_eq!(stopped.words, [""; 0]);
    assert_eq!(reasons(&stopped), [GapReason::GrammarError]);
}
