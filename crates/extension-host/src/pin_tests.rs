use super::*;

fn read(pin: &str) -> Result<Pin, serde_json::Error> {
    serde_json::from_str(pin)
}

/// What stands in the records of runs and in the digests that people approved.
#[test]
fn a_pin_is_written_as_it_always_was_and_says_what_it_is_when_it_is_no_program() {
    let begins = r#"{"id":"example.licences","version":"1.4.0","protocol":1"#;
    for (rest, made_of) in [
        (
            r#","manifest":"aa","program":"bb"}"#,
            MadeOf::Program {
                manifest: "aa".to_owned(),
                program: "bb".to_owned(),
            },
        ),
        (
            r#","kind":"module","manifest":"aa","program":"bb"}"#,
            MadeOf::Module {
                manifest: "aa".to_owned(),
                module: "bb".to_owned(),
            },
        ),
        (r#","kind":"built_in"}"#, MadeOf::BuiltIn),
    ] {
        let written = format!("{begins}{rest}");
        let pin = read(&written).unwrap();
        assert_eq!(pin.made_of, made_of);
        assert_eq!(serde_json::to_string(&pin).unwrap(), written);
    }
    for damaged in [
        r#","manifest":"aa"}"#,
        r#","kind":"module","program":"bb"}"#,
        r#","kind":"built_in","manifest":"aa","program":"bb"}"#,
        r#","kind":"service","manifest":"aa","program":"bb"}"#,
    ] {
        assert!(read(&format!("{begins}{damaged}")).is_err(), "{damaged}");
    }
}
