use super::*;

const COPY: &str = "[run]\ncopy = [\"config/local.toml\", \"fixtures/private\"]\n";

#[test]
fn a_file_that_cannot_be_copied_is_refused_by_its_key_and_the_row() {
    let refused = parsed(&format!("{}{CHECK}", COPY.replace("fixtures", "..")));
    let refused = refused.unwrap_err().to_string();
    assert!(
        refused.starts_with("run.copy: ") && refused.contains("\"../private\""),
        "{refused}"
    );
}

#[test]
fn settings_keep_the_files_to_copy_and_say_nothing_of_a_list_they_lack() {
    for (text, copied) in [
        (CHECK.to_owned(), None),
        (
            format!("{COPY}{CHECK}"),
            Some(serde_json::json!(["config/local.toml", "fixtures/private"])),
        ),
    ] {
        let settings = parsed(&text).unwrap();
        let written = serde_json::to_value(&settings).unwrap();
        assert_eq!(written.get("copy"), copied.as_ref());
        assert_eq!(
            serde_json::from_value::<RunSettings>(written).unwrap(),
            settings
        );
    }
}
