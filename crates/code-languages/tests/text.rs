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

/// What is told of a file of settings.
fn read(text: &[u8], stop: Option<StopReason>) -> FileFacts {
    read_as("config/services.yaml", text, stop)
}

fn read_as(path: &str, text: &[u8], stop: Option<StopReason>) -> FileFacts {
    let languages = Languages::standard();
    let path = RelativePath::parse(path).unwrap();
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
        // No sign between them, a word that speaks of one by its end, and a number behind it.
        ("ENV DB_PASSWORD hunterTwo", &["DB_PASSWORD", "ENV"]),
        ("mysql --password hunterTwo", &["mysql", "password"]),
        ("requirepass hunterTwo", &["requirepass"]),
        ("masterauth hunterTwo", &["masterauth"]),
        ("API_KEY1=hunterTwo", &["API_KEY1"]),
        // What was opened before the word is not opened by its value.
        (
            "if [ -z \"$DB_TOKEN\" ]; then\n  host mail\nfi",
            &["$DB_TOKEN", "DB_TOKEN", "fi", "host", "if", "mail", "z"],
        ),
        (
            "if [ \"$DB_TOKEN\" = hunterTwo ]; then\n  host mail\nfi",
            &["$DB_TOKEN", "DB_TOKEN", "fi", "host", "if", "mail"],
        ),
        // An apostrophe opens nothing, and what a comment opens ends with it.
        (
            "# the token's owner (see\n# below\nhost: mail",
            &["host", "mail", "the", "token"],
        ),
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
        "password: 'hunter''Two\nother: Three'\n",
        "password = \"\"\"\nhunterTwo \"other\"\nThree\n\"\"\"\n",
        "password = <<-END\nhunterTwo\nother=Three\n  END\n",
        "password:\n  - \"hunterTwo\n    other: Three\"\n",
        "password: [\"hunterTwo\", \"other\nThree: 3\"]\n",
        // A flag has its value in the next entry of a list.
        "- --password\n- hunterTwo\n",
        // The setting stands inside a quoted text, and what follows is no text up to a mark.
        "\"password=hunterTwo\nother: Three\"\n",
        "\"password=\" << hunterTwo << other;\n",
        // Up to the last bracket that the value opened, however its lines are indented.
        "password = merge(hunterTwo, {\n    other = \"Three\"\n})\n",
        "password: {other: hunterTwo,\n  Three: Four}\n",
        "password=(\nhunterTwo\n)\n",
        // A bracket in quotes is none.
        "password = [\"hunterTwo)\",\n\"other]\",\n\"Three\"]\n",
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
        // The value stands before the name.
        (
            "- value: |\n    hunterTwo\n  name: password\n",
            &["host", "mail", "name", "password", "value"][..],
        ),
        (
            "value = \"hunterTwo\"\nname = \"password\"\n",
            &["host", "mail", "name", "password", "value"],
        ),
        // Up to the next entry.
        (
            "- name: password\n  value: hunterTwo\n    other\n- name: mail\n  value: Sender\n",
            &["Sender", "host", "mail", "name", "password", "value"],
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
            &["host", "mail", "name", "password"],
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
        // In a comment too.
        (
            "# - name: password\n#   value: hunterTwo\n",
            &["host", "mail", "name", "password", "value"],
        ),
        // In markup the value is the text of the element, in which no bracket means anything, or the
        // element behind a `key`.
        (
            "<a>\n<item name=\"password\">\nhunter(Two\n</item>\n</a>\n",
            &["a", "host", "item", "mail", "name", "password"],
        ),
        (
            "<a>\n<password>\nhunter(Two\n</password>\n</a>\n",
            &["a", "host", "mail", "password"],
        ),
        (
            "<a>\n<key>password</key>\n<data>\nhunterTwo\n</data>\n</a>\n",
            &["a", "data", "host", "key", "mail"],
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
fn of_a_program_no_more_is_left_out_than_what_the_name_of_a_secret_is_given() {
    for (file, text, words) in [
        // From the sign, or from the first quote when that stands before it or there is no sign.
        (
            "mail.c",
            "static const char api_key[32] = \"hunterTwo\";\nint host;\n",
            &["api_key", "char", "const", "host", "int", "static"][..],
        ),
        (
            "mail.c",
            "#define API_KEY \"hunterTwo\"\n",
            &["API_KEY", "define"],
        ),
        (
            "mail.go",
            "const apiKey string = \"hunterTwo\"\n",
            &["apiKey", "const", "string"],
        ),
        (
            "Mail.java",
            "setPassword(\"hunterTwo\");\n",
            &["setPassword"],
        ),
        // The value stands in the next line, or goes on there.
        (
            "Mail.java",
            "setPassword(\n    \"hunterTwo\"\n);\nint host;\n",
            &["host", "int", "setPassword"],
        ),
        (
            "Mail.java",
            "map.put(\"password\",\n    \"hunterTwo\");\nint host;\n",
            &["host", "int", "map", "password", "put"],
        ),
        (
            "mail.go",
            "{\n\tName: \"password\",\n\tValue: \"hunterTwo\",\n}\nvar host = mail\n",
            &["Name", "Value", "host", "mail", "password", "var"],
        ),
        (
            "Mail.java",
            "String apiKey =\n    \"hunterTwo\"\n    + \"other\";\nint host;\n",
            &["String", "apiKey", "host", "int"],
        ),
        (
            "mail.go",
            "var tokens = map[string]string{\n\t\"a\": \"hunterTwo\",\n}\nvar host = mail\n",
            &["host", "mail", "tokens", "var"],
        ),
        (
            "Mail.vue",
            "tokens: [\n\"hunterTwo\"\n],\nhost: mail\n",
            &["host", "mail", "tokens"],
        ),
        (
            "Mail.kt",
            "val token: Names = listOf(\nhunterTwo\n)\nval host = mail\n",
            &["host", "mail", "token", "val"],
        ),
        // What follows the name is no value whose brackets go on, but a body.
        (
            "mail.go",
            "for _, key := range keys {\n\thost(mail)\n}\n",
            &["_", "for", "host", "key", "mail"],
        ),
        // Behind the name of a class stands what it is made from, and then its body.
        (
            "Mail.cs",
            "class TokenStore : Base {\n  Sender host;\n}\n",
            &["Sender", "TokenStore", "class", "host"],
        ),
    ] {
        let facts = read_as(file, text.as_bytes(), None);
        assert_eq!(facts.words, words, "{text}");
        assert_eq!(reasons(&facts), [GapReason::TextUnavailable], "{text}");
    }
}

#[test]
fn a_text_that_sets_no_secret_tells_all_its_words() {
    for (file, text, words) in [
        // The word in brackets is no section.
        (
            "Mail.cs",
            "[Key]\npublic Guid Id { get; } = Guid.NewGuid();\nclass Sender {}\n",
            &[
                "Guid", "Id", "Key", "NewGuid", "Sender", "class", "get", "public",
            ][..],
        ),
        ("mail.yaml", "keyboard: Sender", &["Sender", "keyboard"]),
        (
            "mail.yaml",
            "- value: Sender\n  name: mail\n- value: Three\n",
            &["Sender", "Three", "mail", "name", "value"],
        ),
        // A certificate is for everybody to read.
        (
            "mail.yaml",
            "-----BEGIN CERTIFICATE-----\nSender",
            &["BEGIN", "CERTIFICATE", "Sender"],
        ),
        // The brackets are those of a function and not of a value.
        (
            "mail.sh",
            "get_token() {\n  host mail\n}\n",
            &["get_token", "host", "mail"],
        ),
        // A program uses the name and gives it nothing.
        (
            "mail.cpp",
            "// the password's Sender",
            &["Sender", "password", "s", "the"],
        ),
        (
            "mail.cpp",
            "Token::create(Sender)",
            &["Sender", "Token", "create"],
        ),
        ("mail.cpp", "token == Sender", &["Sender", "token"]),
        ("mail.cpp", "token != Sender", &["Sender", "token"]),
        ("mail.cpp", "token <= Sender", &["Sender", "token"]),
        ("mail.cpp", "token >= Sender", &["Sender", "token"]),
        (
            "mail.c",
            "case TOKEN:\n  Sender();\n",
            &["Sender", "TOKEN", "case"],
        ),
        (
            "mail.go",
            "func VerifyToken(ctx Context) {\n\tSender()\n}\n",
            &["Context", "Sender", "VerifyToken", "ctx", "func"],
        ),
        // The sign stands behind the bracket that the name stands in.
        (
            "Mail.kt",
            "send(token) { host = Sender }",
            &["Sender", "host", "send", "token"],
        ),
        (
            "Mail.cs",
            "Send(token => {\n  Sender();\n});",
            &["Send", "Sender", "token"],
        ),
    ] {
        let facts = read_as(file, text.as_bytes(), None);
        assert_eq!(facts.words, words, "{text}");
        assert_eq!(reasons(&facts), [], "{text}");
    }
}

/// In settings a value may follow its name without a sign, and in a program a word is seldom given what
/// stands behind it.
#[test]
fn the_ending_of_a_file_tells_whether_it_is_a_program_or_holds_settings() {
    let words_of = |file: &str| read_as(file, b"the password of Sender", None).words;
    for file in [
        "mail.go",
        "mail.java",
        "mail.kt",
        "mail.swift",
        "mail.c",
        "mail.h",
        "mail.CPP",
        "mail.cs",
        "mail.rb",
        "mail.scala",
        "mail.vue",
        "mail.svelte",
        "mail.ino",
        "mail.zig",
    ] {
        assert_eq!(
            words_of(file),
            ["Sender", "of", "password", "the"],
            "{file}"
        );
    }
    for file in [
        "mail.yaml",
        "mail.toml",
        "mail.ini",
        "mail.conf",
        "mail.sh",
        "mail.tf",
        "mail.sql",
        "mail.unheard",
        "Dockerfile",
        // The name of a file is no ending.
        "java",
    ] {
        assert_eq!(words_of(file), ["password", "the"], "{file}");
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
