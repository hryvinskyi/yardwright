use std::path::Path;

use yw_domain::run::pipeline::StepOutcome;
use yw_run::{AgentKind, PipelineStep};

use super::super::file::{Compared, ComparisonError, ComparisonFile};
use super::*;

const SHARED: &str = "\
    [run]\nimplementer = \"some-agent\"\ntime = \"30m\"\nvariables = [\"CACHE_DIR\", \"LANG\"]\n\
    [run.implementer_profile]\nmodel = \"example-model\"\nreasoning_effort = \"high\"\n\
    environment = { API_KEY = \"first-secret\", LOG_LEVEL = \"info\" }\n\
    [[run.checks]]\nname = \"build\"\ncommand = \"make\"\n\
    [[run.checks]]\nname = \"tests\"\ncommand = \"make test\"\n";

/// What is compared when the second configuration has these lines, beside the `shared` settings.
fn compared(shared: &str, second: &str) -> Result<Compared, ComparisonError> {
    let text = format!(
        "contract = 1\ntitle = \"A quicker model\"\nsettings = \"run.toml\"\nattempts = 1\n\
         budget_usd = 60\n\
         [[configurations]]\nname = \"now\"\n[configurations.run]\nrounds = 1\n\
         [[configurations]]\nname = \"other\"\n{second}\n\
         [[tasks]]\nname = \"round\"\nat = \"{}\"\ntitle = \"Round\"\ntext = \"round.md\"\n\
         [tasks.accept]\nchecks = [{{ name = \"hidden\", command = \"make hidden\" }}]\n",
        "4f0c".repeat(10)
    );
    ComparisonFile::parse(&text, Path::new("/comparisons/quick")).and_then(|file| file.over(shared))
}

/// The second configuration with these lines.
fn other(second: &str) -> ConfiguredRun {
    compared(SHARED, second).unwrap().configurations.remove(1)
}

fn differences(configured: &ConfiguredRun) -> Vec<(&str, bool)> {
    let differences = configured.differences.iter();
    differences
        .map(|one| (one.key(), one.is_a_condition()))
        .collect()
}

#[test]
fn a_configuration_joins_its_tables_with_the_shared_ones_and_takes_everything_else_whole() {
    let other = other(
        "[configurations.run]\nrounds = 1\nvariables = [\"LANG\"]\n\
         [configurations.run.implementer_profile]\nmodel = \"example-quick\"\n\
         environment = { API_KEY = \"second-secret\" }\n\
         [[configurations.run.checks]]\nname = \"lint\"\ncommand = \"make lint\"\n",
    );
    let settings = &other.run.settings;
    let profile = &settings.implementer_profile;
    assert_eq!(settings.implementer.as_deref(), Some("some-agent"));
    assert_eq!(settings.limits.time(), time::Duration::minutes(30));
    assert_eq!(profile.model.as_deref(), Some("example-quick"));
    assert_eq!(profile.reasoning_effort.as_deref(), Some("high"));
    assert_eq!(profile.environment.len(), 2, "{:?}", profile.environment);
    assert_eq!(settings.variables, ["LANG"]);
    let checks: Vec<_> = settings.checks.iter().map(ProjectCheck::name).collect();
    assert_eq!(checks, ["lint"]);
    assert_eq!(
        differences(&other),
        [
            ("run.checks", true),
            ("run.implementer_profile.environment.API_KEY", false),
            ("run.implementer_profile.model", false),
            ("run.variables", true),
        ]
    );
}

#[test]
fn what_a_configuration_adds_beside_its_settings_is_a_difference_too() {
    let other = other(
        "pipeline = \"careful\"\nfiles = \"skills\"\n[configurations.run]\nrounds = 1\n\
         [configurations.run.reviewer_profile]\nmodel = \"example-model\"\n",
    );
    assert_eq!(other.pipeline.as_str(), "careful");
    assert_eq!(
        differences(&other),
        [
            ("files", false),
            ("pipeline", false),
            ("run.reviewer_profile.model", false)
        ]
    );
}

#[test]
fn another_program_begins_without_the_options_of_the_one_it_replaces() {
    let run = |lines: &str| {
        other(&format!("[configurations.run]\nrounds = 1\n{lines}"))
            .run
            .settings
    };
    let another = run("implementer = \"other-agent\"\nimplementer_profile = { timeout = \"5m\" }");
    assert_eq!(another.implementer.as_deref(), Some("other-agent"));
    assert_eq!(another.implementer_profile.model, None);
    assert_eq!(
        another.implementer_profile.timeout,
        Some(time::Duration::minutes(5))
    );
    let same = run("implementer = \"some-agent\"");
    assert_eq!(
        same.implementer_profile.model.as_deref(),
        Some("example-model")
    );

    // Which program a machine takes that is told of none is not known here.
    let unnamed = SHARED.replace("implementer = \"some-agent\"\n", "");
    let named = "[configurations.run]\nrounds = 1\nimplementer = \"some-agent\"";
    let said = compared(&unnamed, named).unwrap_err().to_string();
    assert!(
        said.contains("`other`") && said.contains("implementer_profile"),
        "{said}"
    );
}

#[test]
fn what_can_write_outside_an_attempt_is_used_only_when_the_file_allows_each_of_it() {
    let allowing = |allowed: &str| {
        let second = format!(
            "allow_outside = [{allowed}]\n[configurations.run]\nrounds = 1\n\
             implementer_profile = {{ tool_servers = [\"docs\"] }}\n\
             [[configurations.run.checks]]\nname = \"licences\"\nextension = \"example.licences\"\n\
             [[configurations.run.executors]]\nname = \"php\"\nextension = \"example.places\"\n\
             [[configurations.run.extensions]]\nmanifest = \"/opt/licences/extension.toml\"\n\
             [[configurations.run.tool_servers]]\nname = \"docs\"\ncommand = \"docs-tools\"\n"
        );
        compared(SHARED, &second)
    };
    for (allowed, missing) in [
        ("", "the tool server 'docs'"),
        ("\"docs\"", "the extension 'example.licences'"),
        (
            "\"docs\", \"example.licences\"",
            "the extension 'example.places'",
        ),
    ] {
        let said = allowing(allowed).unwrap_err().to_string();
        assert!(said.contains("`other`") && said.contains(missing), "{said}");
    }
    let both = allowing("\"docs\", \"example.licences\", \"example.places\", \"unused\"").unwrap();
    let outside: Vec<_> = both
        .configurations
        .iter()
        .map(|one| one.outside.len())
        .collect();
    assert_eq!(outside, [0, 3]);
}

/// A program of agents that tells what its work costs, or does not.
struct Program(&'static str, bool);

impl AgentKind for Program {
    fn name(&self) -> &'static str {
        self.0
    }

    fn command(&self) -> &'static str {
        self.0
    }

    fn tells_cost(&self) -> bool {
        self.1
    }
}

#[test]
fn a_program_that_tells_no_cost_works_only_when_that_is_agreed_and_its_tokens_have_a_limit() {
    let (tells, silent) = (Program("Agent One", true), Program("Agent Two", false));
    let run = |lines: &str| other(&format!("{lines}\n[configurations.run]\nrounds = 1"));
    let limited = |lines: &str| {
        other(&format!(
            "{lines}\n[configurations.run]\nrounds = 1\ntokens = 9000"
        ))
    };
    let refused = Err(ConfigurationFault::NoPrice {
        program: "Agent Two",
    });
    assert_eq!(run("").without_price([&tells, &tells]), Ok(BTreeSet::new()));
    assert_eq!(
        run("unpriced = true").without_price([&tells, &silent]),
        refused
    );
    assert_eq!(limited("").without_price([&silent, &tells]), refused);
    assert_eq!(
        limited("unpriced = true").without_price([&tells, &silent]),
        Ok(BTreeSet::from(["Agent Two"]))
    );
}

#[test]
fn a_pipeline_is_followed_when_it_changes_code_and_needs_nobody() {
    let named = |name: &str| PipelineName::parse(name).unwrap();
    let step = |name: &str, does| PipelineStep::new(named(name), does);
    let answer = Does::Answer {
        instructions: "Say why.".to_owned(),
        outcomes: Vec::new(),
    };
    let answers = vec![step("why", answer)];
    let answers = Pipeline::new(named("why"), "Say why".to_owned(), answers).unwrap();
    let other = other("[configurations.run]\nrounds = 1");
    assert_eq!(other.follows(Pipeline::feature()), Ok(()));
    assert_eq!(
        other.follows(&answers),
        Err(ConfigurationFault::NoWork(named("why")))
    );
    assert_eq!(
        other.follows(Pipeline::plan_first()),
        Err(ConfigurationFault::Approval(PipelineName::plan_first()))
    );
    let decision = Does::Decision {
        question: "Go on?".to_owned(),
        outcomes: ["go", "stop"]
            .map(|word| StepOutcome::parse(word).unwrap())
            .to_vec(),
    };
    let steps = Pipeline::plan_first().steps().iter().cloned();
    let steps = steps.map(|mut step| {
        if step.does == Does::Approval {
            step.does = decision.clone();
        }
        step
    });
    let decided =
        Pipeline::new(named("decided"), "You decide".to_owned(), steps.collect()).unwrap();
    assert_eq!(
        other.follows(&decided),
        Err(ConfigurationFault::Decision(named("decided")))
    );
}
