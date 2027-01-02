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
            on: Some("php".to_owned()),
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

/// Written by hand, each step with a table of its own beneath it and a remark that is its own.
const BY_HAND: &str = r#"contract = 2
title = "Sorted"

[[steps]]
name = "sort"
does = "answer"
instructions = "Say what it is."
outcomes = ["wish", "bug", "question"]

[[steps]]
name = "fix" # the work
does = "work"
[steps.when]
sort = ["wish", "bug"] # both

[[steps]]
name = "checks" # those of run.toml
does = "checks"
when = { sort = ["wish", "bug"] }

[[steps]]
name = "style" # quick
does = "checks"
when.sort = ["bug"]
[[steps.run]]
name = "style"
command = "lint" # the fast one
"#;

#[test]
fn a_step_that_is_written_as_tables_stays_as_it_is_and_goes_with_them_to_another_place() {
    let sorted = |steps: Vec<DescribedStep>| DescriptionDraft::Steps {
        of: BY_HAND.to_owned(),
        title: "Sorted".to_owned(),
        steps,
    };
    let mut steps = steps_of(BY_HAND);
    let same = drafted_text(&name(), &sorted(steps.clone())).unwrap();
    assert_eq!(same, BY_HAND);

    steps.insert(
        3,
        DescribedStep {
            name: "links".to_owned(),
            ..steps[3].clone()
        },
    );
    let moved = drafted_text(&name(), &sorted(steps.clone())).unwrap();
    assert_eq!(steps_of(&moved), steps, "{moved}");
    for kept in [
        "[steps.when]\nsort = [\"wish\", \"bug\"] # both\n",
        "command = \"lint\" # the fast one\n",
    ] {
        assert!(moved.contains(kept), "{moved}");
    }
}

#[test]
fn a_step_with_another_name_is_the_one_that_stood_at_its_place_and_keeps_its_remarks() {
    let mut steps = steps_of(WRITTEN);
    for (place, step) in steps.iter_mut().enumerate() {
        step.was = Some(place);
    }
    steps[1].name = "proof".to_owned();
    // A new step under the name that another one had takes nothing of that.
    steps[2].name = "kinds".to_owned();
    steps.push(DescribedStep {
        was: None,
        name: "types".to_owned(),
        ..steps[2].clone()
    });
    let renamed = drafted_text(&name(), &with(steps)).unwrap();
    for (kept, times) in [
        ("name = \"proof\" # those of run.toml\n", 1),
        ("# as usual", 1),
    ] {
        assert_eq!(renamed.matches(kept).count(), times, "{kept}: {renamed}");
    }
    let kinds = renamed.find("name = \"kinds\"").unwrap();
    assert!(renamed.find("# as usual").unwrap() > kinds, "{renamed}");
    assert!(renamed.find("# as usual").unwrap() < renamed.rfind("[[steps]]").unwrap());
}

#[test]
fn each_pipeline_of_yws_own_has_a_text_that_describes_it() {
    for pipeline in Pipeline::replaceable() {
        let text = text_of_pipeline(pipeline).unwrap();
        let read = read_pipeline(pipeline.name().clone(), &text).unwrap();
        assert_eq!(&read, pipeline, "{text}");
    }
}
