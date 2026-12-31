use super::*;

const STACK: &str = "[[run.clean_up]]\nname = \"stack\"\ncommand = \"make down\"\n";

#[test]
fn repeated_names_are_refused_among_what_cleans_up() {
    let result = parsed(&format!("{CHECK}{STACK}{STACK}"));
    assert_eq!(result, Err(SettingsError::SameName("stack".to_owned())));
}

#[test]
fn settings_keep_what_cleans_up_and_say_nothing_of_a_list_they_lack() {
    let row = serde_json::json!([{"name": "stack", "command": "make down"}]);
    for (text, cleans_up) in [
        (CHECK.to_owned(), None),
        (format!("{CHECK}{STACK}"), Some(row)),
    ] {
        let settings = parsed(&text).unwrap();
        let written = serde_json::to_value(&settings).unwrap();
        assert_eq!(written.get("clean_up"), cleans_up.as_ref());
        let read = serde_json::from_value::<RunSettings>(written);
        assert_eq!(read.unwrap(), settings);
    }
}
