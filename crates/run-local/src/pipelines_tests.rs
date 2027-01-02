use serde_json::json;

use yw_domain::run::pipeline::PipelineName;
use yw_run::Pipeline;

use crate::pipelines::{PipelineFileError, read_pipeline};

fn read(text: &str) -> Result<Pipeline, PipelineFileError> {
    read_pipeline(PipelineName::parse("bug").unwrap(), text)
}

/// A description of these steps, written for the rules this yw knows.
fn of_steps(steps: &str) -> String {
    format!("contract = 1\ntitle = \"A failing test first\"\n{steps}")
}

const WORK: &str = "[[steps]]\nname = \"work\"\ndoes = \"work\"\n";
const CHECKS: &str = "[[steps]]\nname = \"checks\"\ndoes = \"checks\"\n";

#[test]
fn a_file_describes_the_pipeline_it_is_named_after() {
    let read = read(&of_steps(
        r#"
[[steps]]
name = "reproduce"
does = "work"
instructions = "Write one test that fails."

[[steps]]
name = "red"
does = "checks"
expect = "fail"
run = [{ name = "new test", command = "scripts/changed-tests.sh" }]

[[steps]]
name = "fix"
does = "work"
instructions = "Mend it."

[[steps]]
name = "checks"
does = "checks"
"#,
    ));
    let steps = json!([
        { "name": "reproduce", "does": "work", "instructions": "Write one test that fails." },
        {
            "name": "red",
            "does": "checks",
            "run": [{ "name": "new test", "command": "scripts/changed-tests.sh" }],
            "expect": "fail"
        },
        { "name": "fix", "does": "work", "instructions": "Mend it." },
        { "name": "checks", "does": "checks" }
    ]);
    assert_eq!(
        serde_json::to_value(read.unwrap()).unwrap(),
        json!({ "name": "bug", "title": "A failing test first", "steps": steps })
    );
}

#[test]
fn a_file_for_other_rules_is_refused_with_those_this_yw_knows_whatever_else_it_says() {
    for contract in ["3", "0", "-1"] {
        let text = format!("contract = {contract}\nends = \"an answer\"\nsteps = 3\n");
        let refused = read(&text).unwrap_err().to_string();
        assert!(
            refused.contains(&format!("contract {contract}"))
                && refused.contains("this yw knows contracts 1 to 2"),
            "{refused}"
        );
    }
    let unsaid = of_steps(&format!("{WORK}{CHECKS}")).replace("contract = 1\n", "");
    for text in [unsaid.clone(), format!("contract = \"1\"\n{unsaid}")] {
        assert_eq!(read(&text), Err(PipelineFileError::NoContract), "{text}");
    }
}

#[test]
fn a_file_says_what_an_answer_can_come_to_only_by_the_rules_that_know_it() {
    let text = of_steps(
        "[[steps]]\nname = \"triage\"\ndoes = \"answer\"\ninstructions = \"Say what it is.\"\n\
         outcomes = [\"bug\", \"question\"]\n\
         [[steps]]\nname = \"fix\"\ndoes = \"work\"\nwhen = { triage = [\"bug\"] }\n\
         [[steps]]\nname = \"checks\"\ndoes = \"checks\"\nwhen.triage = [\"bug\"]\n",
    );
    let refused = read(&text).unwrap_err().to_string();
    assert_eq!(
        refused,
        "step 'triage': outcomes belongs to contract 2, and the file is written for contract 1"
    );
    let read = read(&text.replace("contract = 1", "contract = 2")).unwrap();
    let steps = &serde_json::to_value(read).unwrap()["steps"];
    assert_eq!(steps[0]["outcomes"], json!(["bug", "question"]));
    assert_eq!(steps[2]["when"], json!({ "triage": ["bug"] }));
}

#[test]
fn a_file_for_earlier_rules_is_told_what_it_says_that_they_do_not_know() {
    let own = "[[steps]]\nname = \"style\"\ndoes = \"checks\"\n\
               run = [{ name = \"style\", command = \"make style\" }]\n";
    let look = "[[steps]]\nname = \"look\"\ndoes = \"answer\"\ninstructions = \"Look.\"\n\
                [[steps]]\nname = \"way\"\ndoes = \"decision\"\nquestion = \"Mend it?\"\n\
                outcomes = [\"mend\", \"leave\"]\n";
    let work = format!("{WORK}{CHECKS}{own}");
    let review = "[[steps]]\nname = \"review\"\ndoes = \"review\"\n";
    for (steps, told) in [
        (
            format!("{work}when_changed = [\"web/**\"]\n"),
            "step 'style': when_changed",
        ),
        (format!("{work}attempts = 2\n"), "step 'style': attempts"),
        (
            format!("{work}{review}beside = true\n"),
            "step 'review': beside",
        ),
        (format!("{look}{WORK}{CHECKS}"), "step 'way': decision"),
    ] {
        let refused = read(&of_steps(&steps)).unwrap_err().to_string();
        let whole = format!("{told} belongs to contract 2, and the file is written for contract 1");
        assert_eq!(refused, whole);
    }
}

#[test]
fn a_refusal_names_the_step_once_and_the_rule() {
    let step = |step: &str| of_steps(&format!("{WORK}{CHECKS}[[steps]]\n{step}"));
    for (text, named, rule) in [
        (
            step("name = \"ship\"\ndoes = \"deploy\"\n"),
            Some("step 'ship'"),
            "not 'deploy'",
        ),
        (
            step("name = \"review\"\ndoes = \"review\"\nagent = \"other\"\n"),
            Some("step 'review'"),
            "unknown field `agent`",
        ),
        (
            step("name = \"Red Step\"\ndoes = \"review\"\n"),
            Some("step 'Red Step'"),
            "lowercase letters",
        ),
        (
            step("does = \"review\"\n"),
            Some("step 3"),
            "missing field `name`",
        ),
        (
            of_steps(WORK),
            Some("step 'work'"),
            "checks comes right after",
        ),
        (of_steps(""), None, "at least one step"),
        (
            format!("name = \"bug\"\n{}", of_steps(&format!("{WORK}{CHECKS}"))),
            None,
            "unknown field `name`",
        ),
        ("contract = 1\ntitle = ".to_owned(), None, "string"),
    ] {
        let refused = read(&text).expect_err(&text).to_string();
        assert!(refused.contains(rule), "{refused}");
        assert_eq!(
            refused.matches("step '").count() + refused.matches("step 3").count(),
            usize::from(named.is_some()),
            "{refused}"
        );
        if let Some(named) = named {
            assert!(refused.starts_with(named), "{refused}");
        }
    }
}
