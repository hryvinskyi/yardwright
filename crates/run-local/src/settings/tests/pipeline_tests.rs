use yw_domain::run::pipeline::PipelineName;

use super::*;

const ROWS: &str = r#"
[[run.pipelines]]
label = "bug"
use = "test-first"
[[run.pipelines]]
label = "Good first issue"
use = "small"
[[run.pipelines]]
label = "docs"
use = "feature"
[[run.pipelines]]
label = "Cafe\u0301"
use = "small"
"#;

fn name(name: &str) -> PipelineName {
    PipelineName::parse(name).unwrap()
}

fn file(text: &str) -> RunFile {
    RunFile::parse(&format!("{text}\n{CHECK}")).unwrap()
}

#[test]
fn the_command_line_comes_before_the_labels_and_the_labels_before_the_line_of_the_file() {
    let line = "[run]\npipeline = \"usual\"\n";
    let both = format!("{line}{ROWS}");
    // The file, what the command line names, the labels of the item, and the pipeline that leads to
    // with whether the labels were asked for.
    for (text, asked, labels, chosen, by_labels) in [
        (both.as_str(), Some("other"), &["bug"][..], "other", false),
        (&both, None, &["BUG"], "test-first", true),
        (&both, None, &["good First Issue"], "small", true),
        (&both, None, &["docs", "bug"], "test-first", true),
        (&both, None, &["docs"], "feature", true),
        (&both, None, &["caf\u{e9}"], "small", true),
        (&both, None, &["debug"], "usual", true),
        (&both, None, &[], "usual", true),
        (ROWS, None, &[], "feature", true),
        (line, None, &["bug"], "usual", false),
        ("", None, &["bug"], "feature", false),
    ] {
        let file = file(text);
        let labels: Vec<String> = labels.iter().map(|label| (*label).to_owned()).collect();
        let pipelines = file.pipelines().unwrap();
        let first = pipelines.choice(asked.map(name).as_ref());
        assert_eq!(first == PipelineChoice::ByLabels, by_labels, "{labels:?}");
        let led = match first {
            PipelineChoice::Known(known) => known,
            PipelineChoice::ByLabels => pipelines.by_labels(&labels),
        };
        assert_eq!(led, name(chosen), "{labels:?}");
        assert_eq!(
            file.settings,
            self::file("").settings,
            "a run that goes on is not held to them"
        );
    }
}

#[test]
fn only_the_label_of_the_first_row_settles_the_pipeline_before_every_label_is_known() {
    let file = file(ROWS);
    let pipelines = file.pipelines().unwrap();
    for (labels, settled) in [
        (&["docs", "BUG"][..], Some("test-first")),
        (&["docs"], None),
        (&[], None),
    ] {
        let known: Vec<String> = labels.iter().map(|label| (*label).to_owned()).collect();
        assert_eq!(
            pipelines.settled_by(&known),
            settled.map(name),
            "{labels:?}"
        );
    }
}

#[test]
fn a_row_that_no_label_or_two_could_lead_by_is_refused_to_a_run_that_starts_and_to_no_other() {
    let row = |label: &str, name: &str| {
        format!("[[run.pipelines]]\nlabel = \"{label}\"\nuse = \"{name}\"\n")
    };
    let refused = |text: &str| {
        let unfit = file(text);
        assert_eq!(unfit.settings, file("").settings, "{text}");
        unfit.pipelines().unwrap_err().clone()
    };
    assert_eq!(
        refused(&format!("{}{}", row("Bug", "one"), row("bug", "two"))),
        SettingsError::SameLabel("bug".to_owned())
    );
    for (text, rule) in [
        (row("", "one"), "label"),
        (row(" bug", "one"), "label"),
        (row("bug\\n", "one"), "label"),
        (row("bug", "Test First"), "name of a pipeline"),
        (
            "[run]\npipeline = \"../bug\"\n".to_owned(),
            "name of a pipeline",
        ),
        (format!("{}title = \"x\"\n", row("bug", "one")), "title"),
    ] {
        let SettingsError::Form(said) = refused(&text) else {
            panic!("{text}");
        };
        assert!(said.contains(rule), "{said}");
    }
}
