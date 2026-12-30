//! What is told of a file that no adapter reads.
#![cfg(test)]

use std::fmt::Write as _;

use yw_code_languages::Languages;
use yw_code_model::facts::{FileFacts, MOST_FACTS};
use yw_code_model::gaps::{GapReason, StopReason};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::place::Place;
use yw_code_model::reader::Budget;

struct Until(Option<StopReason>);

impl Budget for Until {
    fn stop(&self) -> Option<StopReason> {
        self.0
    }
}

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
        (b"", &[]),
    ] {
        let facts = read(text, None);
        assert_eq!(facts.words, words, "{text:?}");
        assert_eq!(reasons(&facts), []);
        assert_eq!(facts.language, Language::text());
    }
}

#[test]
fn a_setting_whose_name_speaks_of_a_secret_tells_no_word_of_its_value() {
    for (text, words) in [
        // Each word that says so, in the ways in which names are written.
        ("DB_PASSWORD=hunterTwo", &["DB_PASSWORD"][..]),
        ("passwd: hunterTwo", &["passwd"]),
        ("passphrase: hunterTwo", &["passphrase"]),
        ("smtp.pass = hunterTwo", &["pass", "smtp"]),
        ("db.pwd=hunterTwo", &["db", "pwd"]),
        ("clientSecret: hunterTwo", &["clientSecret"]),
        ("api_tokens: [hunterTwo, other]", &["api_tokens"]),
        ("mail-credentials: hunterTwo", &["credentials", "mail"]),
        ("signingKey: hunterTwo", &["signingKey"]),
        ("apikey: hunterTwo", &["apikey"]),
        // What may stand around the name and the sign.
        ("'password' => 'hunterTwo',", &["password"]),
        (
            "$mail['password'] = 'hunterTwo';",
            &["$mail", "mail", "password"],
        ),
        ("token := hunterTwo", &["token"]),
        ("<password>hunterTwo</password>", &["password"]),
        // What stands before the setting is told, and what stands behind it may be of the value.
        (
            "{user: sender, password: hunterTwo, host: mail}",
            &["password", "sender", "user"],
        ),
    ] {
        let facts = read(text.as_bytes(), None);
        assert_eq!(facts.words, words, "{text}");
        assert_eq!(reasons(&facts), [GapReason::TextUnavailable], "{text}");
    }
}

#[test]
fn a_secret_value_that_goes_on_is_left_out_to_its_end_and_no_further() {
    for text in [
        "password: |\n  hunterTwo\n\n  other=Three\n",
        "password: >-\n  hunterTwo\n  other=Three\n",
        "password: hunterTwo\n  other\n",
        "password:\n  hunterTwo\n",
        "password:\n- hunterTwo\n- other\n",
        "password=hunterTwo\\\nother\n",
        "password: \"hunterTwo\nother: Three\"\n",
        "password: 'hunterTwo\nother: Three'\n",
        "password: \"hunterTwo\\\"\nother: Three\"\n",
        "password = \"\"\"\nhunterTwo \"other\"\nThree\n\"\"\"\n",
        "password = <<-END\nhunterTwo\nother=Three\n  END\n",
        "password:\n  - \"hunterTwo\n    other: Three\"\n",
        "password: [\"hunterTwo\", \"other\nThree: 3\"]\n",
        // The setting stands inside a quoted text, and what follows is no text up to a mark.
        "\"password=hunterTwo\nother: Three\"\n",
        "\"password=\" << hunterTwo << other;\n",
        // The settings below a name that has no value of its own. Neither an empty line nor a comment
        // ends them, however far left it stands.
        "password:\n  other: hunterTwo\n\n# Three\n  Four: Five\n",
        "password: # Three\n  other: hunterTwo\n",
        "password:\n- other: hunterTwo\n  Three: Four\n",
        "\"password\": {\n  \"other\": \"hunterTwo\"\n},\n",
        "password:\n  other: \"hunterTwo\nThree: 3\"\n  Four: Five\n",
        // The settings of a section, up to the next one.
        "[password]\nother = hunterTwo\n\n; Three\nFour = Five\n[host]\n",
        "[password]\nother = \"\"\"\n[hunterTwo]\n\"\"\"\nThree = Four\n[host]\n",
        // A private key, whether or not a setting has it.
        "password\n-----BEGIN RSA PRIVATE KEY-----\nhunterTwo\n-----END RSA PRIVATE KEY-----\n",
        "password=-----BEGIN PRIVATE KEY-----\nhunterTwo\n-----END PRIVATE KEY-----\n",
    ] {
        let facts = read(format!("{text}host: mail\n").as_bytes(), None);
        assert_eq!(facts.words, ["host", "mail", "password"], "{text}");
        assert_eq!(reasons(&facts), [GapReason::TextUnavailable], "{text}");
    }
}

#[test]
fn the_value_beside_a_name_that_speaks_of_a_secret_is_left_out() {
    for (text, words) in [
        // Up to the next entry.
        (
            "- name: password\n  value: hunterTwo\n    other\n- name: mail\n  value: Sender\n",
            &["Sender", "host", "mail", "name", "password", "value"][..],
        ),
        // What stands further in is of something else, and does not end the entry.
        (
            "- NAME: password\n  ports:\n    value: Sender\n\n# Three\n  VALUE: hunterTwo\n",
            &[
                "NAME", "Sender", "Three", "VALUE", "host", "mail", "password", "ports", "value",
            ],
        ),
        // The name of a `key` is left out itself.
        (
            "- key: password\n  value: hunterTwo\n",
            &["host", "key", "mail", "value"],
        ),
        // The forms of other languages, on one line and on several.
        (
            "{ \"name\": \"password\", \"value\": \"hunterTwo\" }\n",
            &["host", "mail", "name", "password", "value"],
        ),
        (
            "{\n  \"name\": \"password\",\n  \"value\": \"hunterTwo\"\n}\n",
            &["host", "mail", "name", "password", "value"],
        ),
        (
            "{ \"name\": \"password\",\n  \"value\": \"hunterTwo\" }\n",
            &["host", "mail", "name", "password", "value"],
        ),
        (
            "<add value=\"hunterTwo\" name=\"password\"/>\n",
            &["add", "host", "mail", "value"],
        ),
        (
            "<add key=\"password\"\n     value=\"hunterTwo\"/>\n",
            &["add", "host", "key", "mail", "value"],
        ),
        (
            "<name>password</name>\n<value>hunterTwo</value>\n",
            &["host", "mail", "name", "password", "value"],
        ),
    ] {
        let facts = read(format!("{text}host: mail\n").as_bytes(), None);
        assert_eq!(facts.words, words, "{text}");
        assert_eq!(reasons(&facts), [GapReason::TextUnavailable], "{text}");
    }
}

#[test]
fn a_private_key_without_an_end_is_left_out_to_the_end_of_the_text() {
    let text = b"host: mail\n-----BEGIN PGP PRIVATE KEY BLOCK-----\nhunterTwo\n\nport: other\n";
    let facts = read(text, None);
    assert_eq!(facts.words, ["host", "mail"]);
    assert_eq!(reasons(&facts), [GapReason::TextUnavailable]);
}

#[test]
fn what_is_left_out_of_a_text_is_told_once_with_its_first_place() {
    let facts = read(b"host: mail\n  password: hunterTwo\ntoken: other\n", None);
    let [gap] = facts.gaps.as_slice() else {
        panic!("one gap: {:?}", facts.gaps);
    };
    let place = gap.site.map(|site| site.place);
    assert_eq!(place, Some(Place { line: 2, column: 3 }));
    let detail = gap.detail.as_deref().unwrap_or_default();
    assert!(detail.contains("2 values"), "{detail}");
}

#[test]
fn a_text_that_sets_no_secret_tells_all_its_words() {
    for (text, words) in [
        ("keyboard: Sender", &["Sender", "keyboard"][..]),
        (
            "the password of Sender",
            &["Sender", "of", "password", "the"],
        ),
        ("Token::create(Sender)", &["Sender", "Token", "create"]),
        ("token == Sender", &["Sender", "token"]),
        ("token != Sender", &["Sender", "token"]),
        ("token <= Sender", &["Sender", "token"]),
        ("token >= Sender", &["Sender", "token"]),
        (
            "- name: mail\n  value: Sender",
            &["Sender", "mail", "name", "value"],
        ),
        // The word in brackets is no section when no setting stands below it.
        (
            "[Token]\npublic class Sender : Mail",
            &["Mail", "Sender", "Token", "class", "public"],
        ),
        // A certificate is for everybody to read.
        (
            "-----BEGIN CERTIFICATE-----\nSender",
            &["BEGIN", "CERTIFICATE", "Sender"],
        ),
    ] {
        let facts = read(text.as_bytes(), None);
        assert_eq!(facts.words, words, "{text}");
        assert_eq!(reasons(&facts), [], "{text}");
    }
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
