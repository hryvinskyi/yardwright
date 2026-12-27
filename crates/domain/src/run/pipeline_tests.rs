use std::collections::BTreeMap;

use serde_json::json;

use super::pipeline::{
    MachinePipelines, MachinePipelinesError, PipelineChoice, PipelineName, PipelinePlace,
    PipelineTitle, PipelineTitleError,
};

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

#[test]
fn a_title_is_one_line_that_is_shown_as_it_is() {
    let longest = "é".repeat(80);
    for (text, title) in [
        (" A plan first ", "A plan first"),
        (longest.as_str(), longest.as_str()),
    ] {
        assert_eq!(PipelineTitle::parse(text).unwrap().as_str(), title);
    }
    for text in [" ", "two\nlines", "a\u{202e}b", &"é".repeat(81)] {
        let refused = PipelineTitle::parse(text);
        assert_eq!(refused, Err(PipelineTitleError), "{text:?}");
    }
}

#[test]
fn a_title_somebody_wrote_is_shown_without_what_hides_or_breaks_and_by_the_name_when_nothing_is_left()
 {
    let name = PipelineName::parse("bug").unwrap();
    let longest = "é".repeat(80);
    for (written, shown) in [
        (
            " \u{2764}\u{fe0f} A plan\u{200d} first ",
            "\u{2764} A plan first",
        ),
        ("A plan\u{2028}first", "A plan first"),
        (longest.as_str(), longest.as_str()),
        ("\u{ad}\u{200b}", "bug"),
    ] {
        let title = PipelineTitle::shown(&name, written);
        assert_eq!(title.as_str(), shown, "{written:?}");
        assert_eq!(PipelineTitle::parse(shown), Ok(title));
    }
}

#[test]
fn a_machine_names_20_pipelines_at_most_also_when_it_is_read() {
    let named = |count: usize| -> BTreeMap<PipelineName, PipelineChoice> {
        (0..count)
            .map(|number| {
                let name = PipelineName::parse(&format!("p{number}")).unwrap();
                (name, PipelineChoice::Unfit)
            })
            .collect()
    };
    assert!(MachinePipelines::new(named(20)).is_ok());
    assert_eq!(MachinePipelines::new(named(21)), Err(MachinePipelinesError));
    let written = serde_json::to_string(&named(21)).unwrap();
    assert!(serde_json::from_str::<MachinePipelines>(&written).is_err());
}
