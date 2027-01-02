use serde_json::{Value, json};

use yw_domain::run::pipeline::PipelineName;

use super::*;

/// A step that does work, called `name`, with instructions.
fn work(name: &str) -> Value {
    json!({ "name": name, "does": "work", "instructions": "Do your part." })
}

/// A step of the required checks.
fn required(name: &str) -> Value {
    json!({ "name": name, "does": "checks" })
}

/// A step whose commands are these pairs of a name and a command.
fn own(name: &str, commands: &[(&str, &str)]) -> Value {
    let run: Vec<Value> = commands
        .iter()
        .map(|(name, command)| json!({ "name": name, "command": command }))
        .collect();
    json!({ "name": name, "does": "checks", "run": run, "expect": "pass" })
}

/// A step that answers in words, called `name`.
fn answer(name: &str) -> Value {
    json!({ "name": name, "does": "answer", "instructions": "Say how." })
}

fn approval(name: &str) -> Value {
    json!({ "name": name, "does": "approval" })
}

fn review(name: &str) -> Value {
    json!({ "name": name, "does": "review" })
}

fn described(steps: &[Value]) -> Value {
    json!({ "name": "bug", "title": "A failing test first", "steps": steps })
}

fn read(description: &Value) -> Result<Pipeline, String> {
    serde_json::from_value(description.clone()).map_err(|error| error.to_string())
}

/// `description` with `value` in place of its `field`.
fn with(mut description: Value, field: &str, value: &Value) -> Value {
    description[field] = value.clone();
    description
}

#[test]
fn a_description_is_followed_only_when_its_work_is_judged_and_a_refusal_names_the_step_and_the_rule()
 {
    let begins = [work("work"), required("checks")];
    let ending = |step: Value| [&begins[..], &[step]].concat();
    let long = "a".repeat(101);
    let refused: Vec<(Value, Option<&str>, &str)> = vec![
        (described(&[]), None, "at least one step"),
        (
            described(&[required("checks"), work("work"), required("again")]),
            Some("checks"),
            "begins with a step that does work or answers",
        ),
        (
            described(&[approval("agreed"), work("work"), required("checks")]),
            Some("agreed"),
            "begins with a step that does work or answers",
        ),
        (
            described(&[
                answer("plan"),
                required("early"),
                work("work"),
                required("checks"),
            ]),
            Some("early"),
            "no step before it does any",
        ),
        (
            described(&[answer("plan"), review("review")]),
            Some("review"),
            "no step before it does any",
        ),
        (
            described(&ending(answer("report"))),
            Some("report"),
            "an answer stands before the first step that does work",
        ),
        (
            described(&ending(approval("agreed"))),
            Some("agreed"),
            "an approval comes right after an answer",
        ),
        (
            described(&[json!({ "name": "plan", "does": "answer" })]),
            Some("plan"),
            "a step that answers has instructions",
        ),
        (
            described(&[with(answer("plan"), "instructions", &json!(" "))]),
            Some("plan"),
            "instructions are 1 to 4000 characters",
        ),
        (
            described(&[with(answer("plan"), "expect", &json!("pass"))]),
            Some("plan"),
            "only a step of checks has run and expect",
        ),
        (
            described(&[
                answer("plan"),
                with(approval("agreed"), "instructions", &json!("Be kind.")),
            ]),
            Some("agreed"),
            "an approval says nothing of its own",
        ),
        (
            described(&[work("work"), work("more"), required("checks")]),
            Some("work"),
            "checks comes right after",
        ),
        (
            described(&ending(work("more"))),
            Some("more"),
            "checks comes right after",
        ),
        (
            described(&[work("work"), own("lint", &[("lint", "make lint")])]),
            Some("lint"),
            "required checks come right after the last work",
        ),
        (
            described(&[&begins[..], &[review("review"), required("again")]].concat()),
            Some("review"),
            "review is the last step",
        ),
        (
            described(&ending(
                json!({ "name": "red", "does": "checks", "expect": "fail" }),
            )),
            Some("red"),
            "expect stands beside run",
        ),
        (
            described(&[
                json!({ "name": "first", "does": "work" }),
                required("checks"),
                work("second"),
                required("again"),
            ]),
            Some("first"),
            "each of them has instructions",
        ),
        (
            described(&[work("same"), required("same")]),
            Some("same"),
            "another step has that name",
        ),
        (
            described(&ending(own(
                "lint",
                &[("css", "make css"), ("css", "make js")],
            ))),
            Some("lint"),
            "two commands are named 'css'",
        ),
        (
            described(&ending(own("lint", &[("", "make css")]))),
            Some("lint"),
            "the name of a command",
        ),
        (
            described(&ending(own("lint", &[("css\nand js", "make css")]))),
            Some("lint"),
            "the name of a command",
        ),
        (
            described(&ending(own("lint", &[(long.as_str(), "make css")]))),
            Some("lint"),
            "the name of a command",
        ),
        (
            described(&ending(own("lint", &[("css", " ")]))),
            Some("lint"),
            "'css' has no command",
        ),
        (
            described(&ending(own("lint", &[]))),
            Some("lint"),
            "run names at least one command",
        ),
        (
            with(described(&begins), "name", &json!("feature")),
            None,
            "'feature' is the name of the usual pipeline",
        ),
        (
            with(described(&begins), "title", &json!("t".repeat(81))),
            None,
            "title of a pipeline",
        ),
        (
            with(described(&begins), "title", &json!("One\ntwo")),
            None,
            "title of a pipeline",
        ),
        (
            with(described(&begins), "title", &json!(" ")),
            None,
            "title of a pipeline",
        ),
        (
            described(&[
                with(work("work"), "instructions", &json!("i".repeat(4001))),
                required("checks"),
            ]),
            Some("work"),
            "instructions are 1 to 4000 characters",
        ),
        (
            described(&[
                with(work("work"), "instructions", &json!("\n")),
                required("checks"),
            ]),
            Some("work"),
            "instructions are 1 to 4000 characters",
        ),
        (described(&steps_of(13)), None, "at most 12 steps"),
        (
            described(&ending(json!({ "name": "ship", "does": "deploy" }))),
            Some("ship"),
            "does work, checks or review, not 'deploy'",
        ),
        (
            described(&ending(with(
                review("review"),
                "instructions",
                &json!("Be kind."),
            ))),
            Some("review"),
            "only a step that does work has instructions",
        ),
        (
            described(&[with(work("work"), "run", &json!([])), required("checks")]),
            Some("work"),
            "only a step of checks has run and expect",
        ),
        (
            described(&ending(with(review("review"), "agent", &json!("other")))),
            None,
            "unknown field `agent`",
        ),
        (
            described(&ending(json!({
                "name": "lint",
                "does": "checks",
                "run": [{ "name": "css", "command": "make css", "shell": "zsh" }]
            }))),
            None,
            "unknown field `shell`",
        ),
        (
            with(described(&begins), "ends", &json!("an answer")),
            None,
            "unknown field `ends`",
        ),
    ];
    for (description, step, rule) in refused {
        let told = read(&description).expect_err(&description.to_string());
        assert!(told.contains(rule), "{told}: {description}");
        if let Some(step) = step {
            assert!(told.contains(&format!("step '{step}'")), "{told}");
        }
    }
}

/// So many steps, each rule about their order kept.
fn steps_of(many: usize) -> Vec<Value> {
    let judges = (2..many).map(|number| own(&format!("own-{number}"), &[("css", "make css")]));
    [work("work"), required("checks")]
        .into_iter()
        .chain(judges)
        .collect()
}

#[test]
fn a_description_at_every_limit_is_followed() {
    let longest = [
        with(work("work"), "instructions", &json!("é".repeat(4000))),
        required("checks"),
        own("lint", &[("a".repeat(100).as_str(), "make css")]),
    ];
    for description in [
        described(&steps_of(12)),
        with(described(&longest), "title", &json!("é".repeat(80))),
        with(
            described(&longest),
            "title",
            &json!("\u{2764}\u{fe0f} first"),
        ),
        described(&[
            json!({ "name": "only", "does": "work" }),
            required("checks"),
        ]),
    ] {
        assert_eq!(read(&description).err(), None, "{description}");
    }
}

#[test]
fn a_description_is_kept_in_the_shape_it_is_written_in_and_read_back_as_it_was() {
    let mut red = own("red", &[("new test", "scripts/new.sh")]);
    red["expect"] = json!("fail");
    let kept = described(&[
        work("reproduce"),
        red,
        work("fix"),
        required("checks"),
        own("style", &[("css", "make css"), ("js", "make js")]),
        review("review"),
    ]);
    let pipeline = read(&kept).unwrap();
    assert_eq!(serde_json::to_value(&pipeline).unwrap(), kept);
    assert_eq!(
        pipeline
            .commands()
            .map(|own| &*own.command)
            .collect::<Vec<_>>(),
        ["scripts/new.sh", "make css", "make js"]
    );
    assert!(pipeline.has_review() && !pipeline.is_feature());
    assert!(pipeline.has_work());

    for (steps, has_work) in [
        (vec![answer("look"), answer("research")], false),
        (vec![answer("research"), approval("agreed")], false),
        (
            vec![
                answer("plan"),
                approval("agreed"),
                work("build"),
                required("checks"),
            ],
            true,
        ),
    ] {
        let kept = described(&steps);
        let pipeline = read(&kept).unwrap();
        assert_eq!(serde_json::to_value(&pipeline).unwrap(), kept);
        assert_eq!(pipeline.has_work(), has_work, "{kept}");
    }

    let command = StepCommand {
        name: "css".to_owned(),
        command: "make css".to_owned(),
        on: None,
    };
    let unsaid = json!({
        "name": "lint",
        "does": "checks",
        "run": [{ "name": "css", "command": "make css" }]
    });
    assert_eq!(
        serde_json::from_value::<PipelineStep>(unsaid).unwrap(),
        PipelineStep::new(
            PipelineName::parse("lint").unwrap(),
            Does::Checks(Judges::Own {
                commands: vec![command],
                expect: Expect::Pass,
                when_changed: Vec::new(),
            })
        ),
        "commands are to pass where nothing else is said"
    );
}

#[test]
fn the_plan_first_that_comes_with_yw_keeps_every_rule_of_a_description_and_its_work_waits_for_consent()
 {
    let pipeline = Pipeline::plan_first();
    let written = serde_json::to_value(pipeline).unwrap();
    assert_eq!(read(&written).as_ref(), Ok(pipeline));
    let steps: Vec<&str> = pipeline
        .steps()
        .iter()
        .map(|step| step.does.kind())
        .collect();
    assert_eq!(steps, ["answer", "approval", "work", "checks", "review"]);
}
