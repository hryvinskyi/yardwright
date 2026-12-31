//! Agents started and ended for real, with a shell script in place of an agent's program.

use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tempfile::TempDir;

use yw_run::output::{OutputEnd, OutputStage, OutputStream};
use yw_run::step::{RunStepBody, StepText};
use yw_run::tools::ToolServer;
use yw_run::{
    AgentKind, AgentProgram, Answer, Exit, Invocation, Order, Report, RunKey, Said, StepReader,
    StepSink, ToldStep, Work,
};
use yw_run_local::{
    Agent, AgentEnvironment, Agents, Environment, Launched, Outcome, Outputs, Owner, Place,
    StageRecords,
};

#[path = "profile_timeout.rs"]
mod profile_timeout;

/// A program that runs a script and answers with what it printed.
struct Script(&'static str);

impl AgentKind for Script {
    fn name(&self) -> &'static str {
        "The script"
    }

    fn command(&self) -> &'static str {
        "sh"
    }
}

impl AgentProgram for Script {
    fn variables(&self) -> &'static [&'static str] {
        &["SCRIPT_HOME"]
    }

    fn invocation(&self, order: &Order<'_>, _options: &[&'static str]) -> Invocation {
        Invocation {
            program: "sh".to_owned(),
            arguments: vec!["-c".into(), self.0.into()],
            input: order.prompt.to_owned(),
        }
    }

    fn without_hooks(&self) -> &'static str {
        "Give the script yw's hooks."
    }

    fn read(&self, _order: &Order<'_>, exit: &Exit) -> Answer {
        Answer {
            session: None,
            cost: None,
            tokens: None,
            context: None,
            shortened: 0,
            said: if exit.success {
                Said::Done(Report {
                    summary: exit.stdout.clone(),
                    ..Report::default()
                })
            } else {
                Said::Broken(exit.stderr.clone())
            },
        }
    }
}

struct Bench {
    tree: TempDir,
    records: TempDir,
}

impl Bench {
    fn new() -> Self {
        Self {
            tree: tempfile::tempdir().unwrap(),
            records: tempfile::tempdir().unwrap(),
        }
    }

    fn launch(&self, program: &dyn AgentProgram, time: Duration, grace: Duration) -> Launched {
        self.launch_until(program, time, grace, &Arc::default())
    }

    /// Launches `program` until `stop` is raised.
    fn launch_until(
        &self,
        program: &dyn AgentProgram,
        time: Duration,
        grace: Duration,
        stop: &Arc<AtomicBool>,
    ) -> Launched {
        let own = |name: &str| match name {
            "PATH" => std::env::var_os("PATH"),
            other => Some(OsString::from(format!("the person's {other}"))),
        };
        let also = ["TOOLCHAIN".to_owned()];
        let run = RunKey::parse("r-1").unwrap();
        Agents::new(Environment::new(&own, &also), grace, Arc::clone(stop)).launch(
            Agent {
                program,
                environment: &AgentEnvironment::default(),
            },
            &Order {
                prompt: "Fix the refund",
                work: Work::Review,
                budget: None,
                profile: &yw_run::AgentProfile::DEFAULT,
                readable: &[],
            },
            Place {
                owner: Owner::run(&run),
                tree: self.tree.path(),
                records: &self.kept(),
            },
            time,
        )
    }

    /// Where a round of work keeps what its agent prints.
    fn kept(&self) -> StageRecords {
        let name = "0-implementing".to_owned();
        StageRecords::make(self.records.path(), name, OutputStage::Implementing, 1).unwrap()
    }

    /// What a script that must finish printed.
    fn printed(&self, script: &'static str) -> String {
        let minute = Duration::from_secs(60);
        match self.launch(&Script(script), minute, minute).outcome {
            Outcome::Answered(Answer {
                said: Said::Done(printed),
                ..
            }) => printed.summary,
            other => panic!("the script did not finish: {other:?}"),
        }
    }
}

/// Whether the process whose id a script wrote to `file` still runs.
fn runs(file: &Path) -> bool {
    let id = fs::read_to_string(file).unwrap();
    Command::new("ps")
        .args(["-p", id.trim()])
        .output()
        .unwrap()
        .status
        .success()
}

#[test]
fn an_agent_works_in_the_tree_with_its_prompt_on_standard_input() {
    let bench = Bench::new();
    let printed = bench.printed("cat; echo; pwd -P");
    let tree = bench.tree.path().canonicalize().unwrap();
    assert_eq!(printed, format!("Fix the refund\n{}\n", tree.display()));
}

#[test]
fn an_agent_gets_the_named_variables_and_no_other() {
    let printed = Bench::new().printed("env");
    let has = |line: &str| printed.lines().any(|printed| printed == line);
    for passed in [
        "HOME=the person's HOME",
        "SCRIPT_HOME=the person's SCRIPT_HOME",
        "TOOLCHAIN=the person's TOOLCHAIN",
        "YW_RUN=r-1",
    ] {
        assert!(has(passed), "{passed} is not in\n{printed}");
    }
    // Cargo sets the first for every test it runs, so it is there to leak.
    for kept in [
        "CARGO_MANIFEST_DIR",
        "GITHUB_TOKEN",
        "GH_TOKEN",
        "SSH_AUTH_SOCK",
    ] {
        assert!(!printed.contains(kept), "{kept} is in\n{printed}");
    }
}

#[test]
fn git_has_no_credential_to_sign_in_with() {
    let bench = Bench::new();
    let printed = bench.printed(
        "git init -q . && git config credential.helper '!f() { echo username=a; echo password=b; }; f'
         printf 'protocol=https\\nhost=git.example.com\\n' | git credential fill 2>&1 || echo refused
         git ls-remote ssh://git@127.0.0.1:1/x.git 2>/dev/null || echo unreachable",
    );
    assert!(printed.contains("refused"), "{printed}");
    assert!(!printed.contains("password="), "{printed}");
    assert!(printed.ends_with("unreachable\n"), "{printed}");
}

#[test]
fn a_stopped_agent_may_end_by_itself_and_takes_its_commands_along() {
    let bench = Bench::new();
    let stop = Arc::new(AtomicBool::new(false));
    let (started, raised) = (bench.tree.path().join("command"), Arc::clone(&stop));
    let raising = std::thread::spawn(move || {
        while !started.exists() {
            std::thread::sleep(Duration::from_millis(20));
        }
        raised.store(true, Ordering::Relaxed);
    });
    let launched = bench.launch_until(
        &Script(
            "set -m; sleep 300 & echo $! > command.new; mv command.new command
             trap 'echo tidied > tidied; exit 0' TERM
             while :; do sleep 0.1; done",
        ),
        Duration::from_secs(120),
        Duration::from_secs(20),
        &stop,
    );
    raising.join().unwrap();
    assert!(
        matches!(launched.outcome, Outcome::Stopped),
        "{:?}",
        launched.outcome
    );
    assert!(launched.took < Duration::from_secs(15));
    assert!(bench.tree.path().join("tidied").exists());
    assert!(!runs(&bench.tree.path().join("command")));
}

#[test]
fn an_agent_past_its_time_may_end_by_itself_and_takes_its_commands_along() {
    let bench = Bench::new();
    // `set -m` gives the command a process group of its own, as agents' programs do.
    let launched = bench.launch(
        &Script(
            "set -m; sleep 300 & echo $! > command
             trap 'echo tidied > tidied; exit 0' TERM
             while :; do sleep 0.1; done",
        ),
        Duration::from_secs(1),
        Duration::from_secs(20),
    );
    assert!(matches!(launched.outcome, Outcome::OutOfTime));
    assert!(launched.took >= Duration::from_secs(1));
    assert!(launched.took < Duration::from_secs(15));
    assert!(bench.tree.path().join("tidied").exists());
    assert!(!runs(&bench.tree.path().join("command")));
}

#[test]
fn an_agent_that_will_not_end_is_killed_with_what_it_left_behind() {
    let bench = Bench::new();
    // The command's parent ends at once, so by the limit the command descends from nobody.
    let launched = bench.launch(
        &Script(
            "trap '' TERM
             (set -m; sleep 300 & echo $! > command; sleep 3)
             while :; do sleep 0.1; done",
        ),
        Duration::from_secs(5),
        Duration::from_millis(300),
    );
    assert!(matches!(launched.outcome, Outcome::OutOfTime));
    assert!(!runs(&bench.tree.path().join("command")));
}

#[test]
fn a_process_an_agent_leaves_behind_does_not_hold_up_its_answer() {
    let bench = Bench::new();
    let started = Instant::now();
    bench.printed("sleep 20 & echo $! > command; echo done");
    assert!(started.elapsed() < Duration::from_secs(10));
    let id = fs::read_to_string(bench.tree.path().join("command")).unwrap();
    Command::new("kill").arg(id.trim()).status().unwrap();
}

#[test]
fn a_program_that_is_not_there_is_named() {
    struct Missing;
    impl AgentKind for Missing {
        fn name(&self) -> &'static str {
            "The missing one"
        }

        fn command(&self) -> &'static str {
            "yw-no-such-program"
        }
    }

    impl AgentProgram for Missing {
        fn variables(&self) -> &'static [&'static str] {
            &[]
        }

        fn invocation(&self, _order: &Order<'_>, _options: &[&'static str]) -> Invocation {
            Invocation {
                program: "yw-no-such-program".to_owned(),
                arguments: Vec::new(),
                input: String::new(),
            }
        }

        fn without_hooks(&self) -> &'static str {
            "Give the script yw's hooks."
        }

        fn read(&self, _order: &Order<'_>, exit: &Exit) -> Answer {
            panic!("nothing ran, yet it was read: {exit:?}");
        }
    }
    let launched = Bench::new().launch(&Missing, Duration::from_secs(5), Duration::ZERO);
    assert!(
        matches!(&launched.outcome, Outcome::NotRun(why) if why.starts_with("The missing one could not be run")),
        "{launched:?}"
    );
}

/// Hears the steps, and lets a script that waits for it go on: each is a file of the tree.
struct Heard<'a> {
    tree: &'a Path,
    said: Mutex<Vec<String>>,
}

impl StepSink for Heard<'_> {
    fn told(&self, step: ToldStep) {
        if let RunStepBody::Said { text, .. } = step.body {
            fs::write(self.tree.join(text.start()), "").unwrap();
            self.said.lock().unwrap().push(text.start().to_owned());
        }
    }
}

/// Every line is something the agent said.
struct Lines;

impl StepReader for Lines {
    fn read(&mut self, line: &str) -> Vec<ToldStep> {
        vec![ToldStep {
            agent: None,
            body: RunStepBody::Said {
                text: StepText::of(line),
                review: None,
            },
        }]
    }
}

/// A program that is a script of its own, and has an option older versions do not have.
struct Installed {
    program: &'static str,
}

impl Installed {
    /// Puts a program in `tree` whose help is `help` and which works as `works`.
    fn in_tree(tree: &Path, help: &str, works: &str) -> Self {
        use std::os::unix::fs::PermissionsExt as _;
        let program = tree.join("agent");
        let script =
            format!("#!/bin/sh\nif [ \"$1\" = --help ]; then echo '{help}'; exit; fi\n{works}\n");
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        Self {
            program: Box::leak(program.display().to_string().into_boxed_str()),
        }
    }

    /// What was heard of it, told `time` to work.
    fn heard(&self, bench: &Bench, time: Duration) -> (Launched, Vec<String>) {
        let heard = Heard {
            tree: bench.tree.path(),
            said: Mutex::default(),
        };
        let own = |name: &str| std::env::var_os(name);
        let stop = Arc::default();
        let agents = Agents::new(Environment::new(&own, &[]), Duration::ZERO, stop).telling(&heard);
        let run = RunKey::parse("r-1").unwrap();
        let records = bench.kept();
        let place = Place {
            owner: Owner::run(&run),
            tree: bench.tree.path(),
            records: &records,
        };
        let order = Order {
            prompt: "Fix the refund",
            work: Work::Review,
            budget: None,
            profile: &yw_run::AgentProfile::DEFAULT,
            readable: &[],
        };
        let agent = Agent {
            program: self,
            environment: &AgentEnvironment::default(),
        };
        let launched = agents.launch(agent, &order, place, time);
        (launched, heard.said.into_inner().unwrap())
    }
}

impl AgentKind for Installed {
    fn name(&self) -> &'static str {
        "The installed one"
    }

    fn command(&self) -> &'static str {
        self.program
    }
}

impl AgentProgram for Installed {
    fn variables(&self) -> &'static [&'static str] {
        &[]
    }

    fn optional(&self) -> &'static [&'static str] {
        &["--more"]
    }

    fn invocation(&self, order: &Order<'_>, options: &[&'static str]) -> Invocation {
        Invocation {
            program: self.program.to_owned(),
            arguments: options.iter().map(|&option| option.into()).collect(),
            input: order.prompt.to_owned(),
        }
    }

    fn read(&self, order: &Order<'_>, exit: &Exit) -> Answer {
        Script("").read(order, exit)
    }

    fn steps(&self, _tree: &Path, _tool_servers: &[ToolServer]) -> Box<dyn StepReader> {
        Box::new(Lines)
    }

    fn without_hooks(&self) -> &'static str {
        "Give the script yw's hooks."
    }
}

/// The program goes on only once its first step was heard.
#[test]
fn a_step_is_heard_while_the_agent_still_works() {
    let bench = Bench::new();
    let works = "echo first; until [ -f first ]; do sleep 0.05; done; printf last";
    let agent = Installed::in_tree(bench.tree.path(), "", works);
    let (launched, heard) = agent.heard(&bench, Duration::from_secs(60));
    assert!(
        matches!(launched.outcome, Outcome::Answered(_)),
        "{launched:?}"
    );
    assert_eq!(heard, ["first", "last"]);
}

#[test]
fn an_agent_that_is_ended_has_told_what_it_did() {
    let bench = Bench::new();
    let agent = Installed::in_tree(bench.tree.path(), "", "echo first; sleep 300");
    let (launched, heard) = agent.heard(&bench, Duration::from_secs(3));
    assert!(
        matches!(launched.outcome, Outcome::OutOfTime),
        "{launched:?}"
    );
    assert_eq!(heard, ["first"]);
}

#[test]
fn an_option_is_used_only_when_the_installed_program_names_it() {
    for (help, heard_of) in [
        ("  --more  Say more", "with --more"),
        ("  --more-colors  Paint it", "with "),
    ] {
        let bench = Bench::new();
        let agent = Installed::in_tree(bench.tree.path(), help, "echo \"with $*\"");
        let (_, heard) = agent.heard(&bench, Duration::from_secs(60));
        assert_eq!(heard, [heard_of], "{help}");
    }
}

#[test]
fn an_agent_started_again_leaves_what_the_first_one_printed_and_how_each_ended_is_told() {
    let bench = Bench::new();
    let time = Duration::from_secs(60);
    bench.launch(&Script("echo one; echo a warning >&2"), time, time);
    let short = Duration::from_millis(500);
    bench.launch(&Script("echo two; sleep 30"), short, Duration::ZERO);

    let outputs = Outputs::of(bench.records.path());
    let listed = outputs.told(|_| true, None).unwrap();
    let told: Vec<_> = listed
        .iter()
        .map(|one| {
            let file = outputs.open(one.number).unwrap().unwrap();
            let printed = std::io::read_to_string(file).unwrap();
            (one.program.as_str(), one.stream, one.end.unwrap(), printed)
        })
        .collect();
    let line = |stream, end, printed: &str| ("The script", stream, end, printed.to_owned());
    // Nothing was printed to the second one's error stream, so it is not told of.
    assert_eq!(
        told,
        [
            line(OutputStream::Out, OutputEnd::Passed, "one\n"),
            line(OutputStream::Err, OutputEnd::Passed, "a warning\n"),
            line(OutputStream::Out, OutputEnd::OutOfTime, "two\n"),
        ]
    );
}
