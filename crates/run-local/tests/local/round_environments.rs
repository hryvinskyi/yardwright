//! Which commands of a run get what a person gives its agents.

use yw_domain::run::setup::RunRole;
use yw_domain::run::tools::{ServerIs, ServerProgram, ToolServer};
use yw_run::Does;

use super::round_steps::{pipeline, required, work};
use super::*;

#[test]
fn what_an_agent_is_given_reaches_its_work_and_its_answers_and_no_other_command() {
    let mut factory = Factory::new(&format!("1) echo 'Read it.' ;;\n{RIGHT}"), APPROVE, 0);
    // The terminal has it too, and passes that on to every command.
    factory.terminal = vec![("LOG_LEVEL", "terminal")];
    factory.settings.variables = vec!["LOG_LEVEL".to_owned()];
    let file = RunFile::parse(
        "[run.implementer_profile]\nenvironment = { LOG_LEVEL = \"profile\" }\n\
         [[run.checks]]\nname = \"tests\"\ncommand = \"true\"\n",
    );
    let given = file.unwrap();
    let given = given.environment(None, RunRole::Implementer).unwrap();
    factory.given.implementer = given.clone();
    let seen = factory.bench.dir.path().join("seen");
    let sees = |who: &str| format!("echo {who} \"$LOG_LEVEL\" >> '{}'", seen.display());
    factory.settings.prepare = vec![CheckCommand {
        name: "prepare".to_owned(),
        command: sees("preparation"),
    }];
    let tests = &mut factory.settings.checks[0].command;
    *tests = format!("{tests} && {}", sees("check"));

    let steps = pipeline(vec![
        (
            "look",
            Does::Answer {
                instructions: "Say why refunds are slow.".to_owned(),
            },
        ),
        ("work", work("Skip the refund.")),
        ("checks", required()),
        ("review", Does::Review),
    ]);
    let place = factory
        .bench
        .trees
        .make(&key("r-1"), &branch(), &factory.settings.base)
        .unwrap();
    let run = Run::new(key("r-1"), ItemId(42), factory.settings.limits)
        .following(steps)
        .after(Step::Assigned(place), Spent::default())
        .unwrap();
    let progress = factory.go_on(Progress::of(run), |_| {});
    assert_eq!(*progress.run.state(), published());

    let of = |agent: &Scripted, call| (agent.work(call), agent.log_level(call));
    let has = |work: &str, value: &str| (work.to_owned(), value.to_owned());
    assert_eq!(of(&factory.implementer, 1), has("answer", "profile"));
    assert_eq!(of(&factory.implementer, 2), has("implement", "profile"));
    assert_eq!(of(&factory.reviewer, 1), has("review", "terminal"));
    assert_eq!(read(&seen), "preparation terminal\ncheck terminal\n");
}

#[test]
fn a_tool_server_that_only_the_tree_could_have_is_not_started() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    factory.terminal = vec![("PATH", "./bin:/usr/bin:/bin")];
    let program = ServerProgram::parse("tracker-tools".to_owned(), Vec::new());
    let servers = &mut factory.settings.implementer_profile.tool_servers;
    servers.push(ToolServer {
        name: "tracker".parse().unwrap(),
        is: ServerIs::Program(program.unwrap()),
    });
    let progress = factory.work();
    let State::Failed(Failure::Broken(why)) = progress.run.state() else {
        panic!("{:?}", progress.run.state());
    };
    assert!(why.contains("tracker") && why.contains("PATH"), "{why}");
    assert_eq!(factory.implementer.calls(), 0);
}
