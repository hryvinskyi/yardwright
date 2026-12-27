use serde_json::json;

use super::pipeline::PipelinePlace;

#[test]
fn a_place_is_read_back_only_when_a_pipeline_can_have_it() {
    let place = |name: &str, number: u32, of: u32| json!({ "name": name, "step": "red", "number": number, "of": of });
    for (told, stands) in [
        (place("bug", 1, 1), true),
        (place("bug", 12, 12), true),
        (place("bug", 0, 5), false),
        (place("bug", 6, 5), false),
        (place("bug", 1, 13), false),
        (place("Bug", 1, 5), false),
        (place("a_bug", 1, 5), false),
    ] {
        let read = serde_json::from_value::<PipelinePlace>(told.clone());
        assert_eq!(read.is_ok(), stands, "{told}");
        if let Ok(read) = read {
            assert_eq!(serde_json::to_value(read).unwrap(), told);
        }
    }
}
