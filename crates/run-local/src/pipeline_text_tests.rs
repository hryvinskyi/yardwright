use yw_domain::run::machine_pipelines::DescribedCommand;

use super::*;

const WRITTEN: &str = r#"# Ours.
contract = 1
title = "Quick" # short

# The work itself.
[[steps]]
name = "write"
does = "work"
instructions = '''
Keep it short.
'''

[[steps]]
name = "checks" # those of run.toml
does = "checks"

[[steps]]
name = "types"
does = "checks"
run = [{ name = "types", command = "typecheck" }]
expect = "pass" # as usual
"#;

fn name() -> PipelineName {
    PipelineName::parse("quick").unwrap()
}

fn steps_of(text: &str) -> Vec<DescribedStep> {
    let pipeline = read_pipeline(name(), text).unwrap();
    pipeline.steps().iter().map(described_step).collect()
}

fn with(steps: Vec<DescribedStep>) -> DescriptionDraft {
    DescriptionDraft::Steps {
        of: WRITTEN.to_owned(),
        title: "Quick".to_owned(),
        steps,
    }
}

#[test]
fn steps_that_say_what_the_text_says_leave_it_as_it_is_and_a_change_touches_its_own_lines_alone() {
    let steps = steps_of(WRITTEN);
    let same = drafted_text(&name(), &with(steps.clone())).unwrap();
    assert_eq!(same, WRITTEN);

    let mut steps = steps;
    steps[0].instructions = Some("Keep it short.\nName the rule.\n".to_owned());
    steps.push(DescribedStep {
        name: "style".to_owned(),
        does: "checks".to_owned(),
        run: vec![DescribedCommand {
            name: "style".to_owned(),
            command: "lint \"web\"".to_owned(),
        }],
        when_changed: vec!["web/**".to_owned()],
        attempts: Some(2),
        ..DescribedStep::default()
    });
    let changed = drafted_text(&name(), &with(steps.clone())).unwrap();
    assert_eq!(steps_of(&changed), steps);
    for kept in [
        "# Ours.\n",
        "title = \"Quick\" # short\n",
        "# The work itself.\n[[steps]]\n",
        "name = \"checks\" # those of run.toml\n",
        "contract = 2\n",
    ] {
        assert!(changed.contains(kept), "{kept}: {changed}");
    }

    steps.swap(1, 2);
    steps.remove(1);
    steps.insert(
        0,
        DescribedStep {
            name: "look".to_owned(),
            does: "answer".to_owned(),
            instructions: Some("Look.".to_owned()),
            ..DescribedStep::default()
        },
    );
    let moved = drafted_text(&name(), &with(steps.clone())).unwrap();
    assert_eq!(steps_of(&moved), steps, "{moved}");
}

#[test]
fn each_pipeline_of_yws_own_has_a_text_that_describes_it() {
    for pipeline in Pipeline::replaceable() {
        let text = text_of_pipeline(pipeline).unwrap();
        let read = read_pipeline(pipeline.name().clone(), &text).unwrap();
        assert_eq!(&read, pipeline, "{text}");
    }
}
