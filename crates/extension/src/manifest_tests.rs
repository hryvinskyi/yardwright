use super::*;
use crate::settings::{Setting, SettingKind, Settings, SettingsRefused};

const LICENCES: &str = r#"contract = 1
id = "example.licences"
version = "1.4.0"
protocols = [1, 7]
program = "bin/licences"
arguments = ["--serve"]
operations = ["check", "report"]
variables = ["LICENCES_TOKEN"]

[settings]
allow = { type = "texts", required = true }
strict = { type = "boolean" }
depth = { type = "integer" }
list = { type = "text" }
"#;

fn with(old: &str, new: &str) -> Result<Manifest, ManifestError> {
    assert_eq!(LICENCES.matches(old).count(), 1, "{old}");
    Manifest::parse(&LICENCES.replace(old, new))
}

#[test]
fn a_manifest_says_what_the_program_is_and_how_it_is_started() {
    let manifest = Manifest::parse(LICENCES).unwrap();
    assert_eq!(manifest.id().as_str(), "example.licences");
    assert_eq!(manifest.version().as_str(), "1.4.0");
    assert_eq!(manifest.runs(), &Runs::Program("bin/licences".to_owned()));
    assert_eq!(manifest.arguments(), ["--serve"]);
    assert!(manifest.variables().iter().eq(["LICENCES_TOKEN"]));
    assert!(manifest.does(Operation::Check));
    assert_eq!(manifest.protocol().map(Protocol::number), Some(1));

    let other = with(r#"["check", "report"]"#, r#"["report"]"#).unwrap();
    assert!(!other.does(Operation::Check));
    assert_eq!(with("[1, 7]", "[7]").unwrap().protocol(), None);
}

#[test]
fn a_manifest_names_a_module_with_the_memory_that_it_may_have() {
    let program = "program = \"bin/licences\"\n";
    let runs = |new: &str| with(program, new).map(|manifest| manifest.runs().clone());
    let module = |memory_mib| {
        let file = "licences.wasm".to_owned();
        Ok(Runs::Module { file, memory_mib })
    };
    let named = "module = \"licences.wasm\"\n";
    assert_eq!(runs(named), module(256));
    let limited = |limit: &str| format!("{named}limits = {{ {limit} }}\n");
    assert_eq!(runs(&limited("")), module(256));
    assert_eq!(runs(&limited("memory_mib = 1")), module(1));
    assert_eq!(runs(&limited("memory_mib = 1024")), module(1024));

    for (new, why) in [
        (String::new(), "one of the keys 'program' and 'module'"),
        (
            format!("{program}{named}"),
            "one of the keys 'program' and 'module'",
        ),
        (
            format!("{program}limits = {{}}\n"),
            "'limits' goes with 'module' only",
        ),
        (limited("memory_mib = 0"), "'memory_mib' has to be"),
        (limited("memory_mib = 1025"), "'memory_mib' has to be"),
        (limited("network = true"), "line 6: unknown field `network`"),
        (
            "module = \"../licences.wasm\"\n".to_owned(),
            "'module' has to be",
        ),
    ] {
        let refused = runs(&new).unwrap_err().to_string();
        assert!(refused.contains(why), "{new}: {refused}");
    }
    let module = LICENCES.replace(program, named);
    for operation in ["publish", "published", "provide\", \"execute\", \"release"] {
        let publishes = module.replace("report", operation);
        let refused = Manifest::parse(&publishes).unwrap_err().to_string();
        assert!(refused.contains("a module can do a 'check'"), "{refused}");
    }
}

#[test]
fn a_program_lends_places_by_all_three_operations_or_by_none() {
    let doing = |operations: &str| with("report", operations);
    assert!(doing(r#"provide", "execute", "release"#).is_ok());
    for part in ["provide", r#"execute", "release"#] {
        let refused = doing(part).unwrap_err().to_string();
        assert!(refused.contains("go together"), "{part}: {refused}");
    }
}

#[test]
fn a_manifest_of_a_later_contract_is_told_from_a_damaged_one() {
    let later = with("contract = 1", "contract = 2\nsandbox = true");
    assert_eq!(later, Err(ManifestError::Contract(2)));
    assert_eq!(with("contract = 1\n", ""), Err(ManifestError::NoContract));
}

#[test]
fn a_manifest_of_another_form_is_refused_by_the_line_that_is_wrong() {
    for (old, new, why) in [
        (
            "contract = 1",
            "contract = 1\nsandbox = true",
            "line 2: unknown field `sandbox`",
        ),
        (
            r#"version = "1.4.0""#,
            "version = 1",
            "line 3: invalid type: integer `1`",
        ),
        (r#""1.4.0""#, r#""1.4 beta""#, "line 3: 'version' has to be"),
        (r#"type = "text" "#, r#"type = "date" "#, "line 14: "),
        ("protocols = [1, 7]", "protocols = [1, 7", "line 5: "),
        (r#"version = "1.4.0""#, "", "missing field `version`"),
    ] {
        let refused = with(old, new).unwrap_err();
        assert!(matches!(refused, ManifestError::Form(_)), "{refused:?}");
        assert!(refused.to_string().starts_with(why), "{new}: {refused}");
    }
}

#[test]
fn a_manifest_with_a_value_that_cannot_be_is_refused() {
    let long = format!(r#"id = "example.{}""#, "a".repeat(93));
    for (old, new) in [
        (r#"id = "example.licences""#, r#"id = "licences""#),
        (r#"id = "example.licences""#, r#"id = "Example.licences""#),
        (r#"id = "example.licences""#, r#"id = "example..licences""#),
        (r#"id = "example.licences""#, r#"id = "example.-a""#),
        (r#"id = "example.licences""#, &long),
        (r#"version = "1.4.0""#, r#"version = """#),
        (r#"version = "1.4.0""#, r#"version = "1.4 beta""#),
        ("[1, 7]", "[]"),
        (r#""bin/licences""#, r#""""#),
        (r#""bin/licences""#, r#""/usr/bin/licences""#),
        (r#""bin/licences""#, r#""../licences""#),
        (r#""bin/licences""#, r#""bin/../../licences""#),
        (r#"["check", "report"]"#, "[]"),
        (r#"["LICENCES_TOKEN"]"#, r#"["LICENCES-TOKEN"]"#),
        (r#"["LICENCES_TOKEN"]"#, r#"["1TOKEN"]"#),
    ] {
        assert!(with(old, new).is_err(), "{new}");
    }
    let longest = format!(r#"id = "example.{}""#, "a".repeat(92));
    assert!(with(r#"id = "example.licences""#, &longest).is_ok());
}

#[test]
fn a_program_takes_the_settings_it_names_and_no_other() {
    let manifest = Manifest::parse(LICENCES).unwrap();
    let texts = Setting::Texts(vec!["MIT".to_owned()]);
    let accept = |more: &[(&str, Setting)]| {
        let given = more
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.clone()));
        manifest.settings().accept(&given.collect::<Settings>())
    };
    let allow = ("allow", texts.clone());
    let all = [
        allow.clone(),
        ("strict", Setting::Boolean(true)),
        ("depth", Setting::Integer(3)),
        ("list", Setting::Text("MIT".to_owned())),
    ];
    assert_eq!(accept(&all), Ok(()));
    assert_eq!(accept(&all[..1]), Ok(()));
    assert_eq!(
        accept(&all[1..]),
        Err(SettingsRefused::Missing("allow".to_owned()))
    );
    assert_eq!(
        accept(&[allow.clone(), ("deny", texts.clone())]),
        Err(SettingsRefused::Unknown("deny".to_owned()))
    );
    assert_eq!(
        accept(&[allow, ("depth", texts)]),
        Err(SettingsRefused::OtherKind {
            name: "depth".to_owned(),
            wanted: SettingKind::Integer,
            given: SettingKind::Texts,
        })
    );
}

#[test]
fn a_setting_is_read_as_what_it_is_written_as() {
    let read = |text: &str| toml::from_str::<Settings>(text).map(|mut all| all.remove("a"));
    for (text, value) in [
        ("a = true", Setting::Boolean(true)),
        ("a = 3", Setting::Integer(3)),
        ("a = \"3\"", Setting::Text("3".to_owned())),
        ("a = [\"3\"]", Setting::Texts(vec!["3".to_owned()])),
    ] {
        assert_eq!(read(text), Ok(Some(value)), "{text}");
    }
    for text in ["a = 1.5", "a = [1]", "a = { b = 1 }", "a = 2026-12-31"] {
        let refused = read(text).unwrap_err().to_string();
        assert!(
            refused.contains("a setting is a text, a list of texts"),
            "{text}: {refused}"
        );
    }
}
