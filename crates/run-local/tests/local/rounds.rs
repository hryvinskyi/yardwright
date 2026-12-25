//! A run's rounds with scripts in place of the agents and of `gh`, and real git and checks.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use yw_domain::ids::ItemId;
use yw_domain::review::PrRef;
use yw_run::{
    AgentProgram, AgentSession, Answer, Exit, Failure, Invocation, ItemBrief, Money, Order, Report,
    Run, Said, Spent, State, Step, Work, read_report, read_review,
};
use yw_run_local::{
    Agents, CheckCommand, Checker, Environment, HOOKS_SEEN, Progress, Publisher, Rounds,
    RunSettings,
};

use crate::publish::{GH, fixture_forge};
use crate::trees::{Bench, branch, git, key};

#[path = "round_evidence.rs"]
mod round_evidence;

/// An agent that runs a script, numbering its calls and keeping each prompt and the session it
/// was told to go on with in `log`. It answers what the script printed: as a review when it was
/// asked for one. Each call costs a thousandth of a dollar.
struct Scripted {
    log: PathBuf,
    script: String,
}

impl Scripted {
    /// An agent whose call number `n` runs the branch of `cases` for `n` in a shell `case`.
    fn new(log: PathBuf, cases: &str) -> Self {
        fs::create_dir_all(&log).unwrap();
        let proof = log
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("records")
            .join(HOOKS_SEEN);
        let script = format!(
            "log='{}'\nif [ -f \"$log/hooks\" ]; then touch '{}'; fi\nn=$(( $(cat \"$log/count\" 2>/dev/null || echo 0) + 1 ))\necho $n > \"$log/count\"\n\
             cat > \"$log/prompt-$n\"\necho \"$1\" > \"$log/session-$n\"\ncase $n in\n{cases}\nesac\n",
            log.display(),
            proof.display()
        );
        Self { log, script }
    }

    fn calls(&self) -> u32 {
        fs::read_to_string(self.log.join("count"))
            .map(|count| count.trim().parse().unwrap())
            .unwrap_or(0)
    }

    fn prompt(&self, call: u32) -> String {
        fs::read_to_string(self.log.join(format!("prompt-{call}"))).unwrap()
    }

    fn session(&self, call: u32) -> String {
        fs::read_to_string(self.log.join(format!("session-{call}")))
            .unwrap()
            .trim()
            .to_owned()
    }
}

impl AgentProgram for Scripted {
    fn name(&self) -> &'static str {
        "The scripted agent"
    }

    fn command(&self) -> &'static str {
        "sh"
    }

    fn variables(&self) -> &'static [&'static str] {
        &[]
    }

    fn invocation(&self, order: &Order<'_>, _options: &[&'static str]) -> Invocation {
        let session = order.work.session().map(|session| session.id.clone());
        Invocation {
            program: "sh".to_owned(),
            arguments: vec![
                "-c".into(),
                self.script.clone().into(),
                "agent".into(),
                session.unwrap_or_default().into(),
            ],
            input: order.prompt.to_owned(),
        }
    }

    fn without_hooks(&self) -> &'static str {
        "Give the script yw's hooks."
    }

    fn read(&self, order: &Order<'_>, exit: &Exit) -> Answer {
        let said = match order.work {
            Work::Review => match read_review(exit.stdout.trim()) {
                Ok(review) => Said::Reviewed(review),
                Err(error) => Said::Broken(error.to_string()),
            },
            Work::Implement { .. } if exit.stdout.trim() == BROKE_OFF => {
                Said::Broken(BROKE_OFF.to_owned())
            }
            Work::Implement { .. } => read_report(exit.stdout.trim()).unwrap_or_else(|_| {
                Said::Done(Report {
                    summary: exit.stdout.clone(),
                    assumptions: Vec::new(),
                    reply: String::new(),
                    title: String::new(),
                })
            }),
        };
        Answer {
            session: Some(AgentSession {
                id: "s-1".to_owned(),
                cost: None,
            }),
            cost: Some(Money::from_micros(1000)),
            tokens: None,
            said,
        }
    }
}

const BROKE_OFF: &str = "The connection was lost.";
const RIGHT: &str =
    "*) echo 'fn refund() { skip_zero() }' > refund.rs; echo 'Skipped refunds of zero.' ;;";
const WRONG_THEN_RIGHT: &str = "1) echo 'fn refund() { charge() }' > refund.rs; echo 'Tried.' ;;\n\
     *) echo 'fn refund() { skip_zero() }' > refund.rs; echo 'Skipped refunds of zero.' ;;";
const APPROVE: &str = r#"*) echo '{"verdict":"approve","findings":[]}' ;;"#;
const REVISE: &str = r#"echo '{"verdict":"revise","findings":[{"file":"refund.rs","line":1,"problem":"name the rule"}]}' ;;"#;

struct Factory {
    bench: Bench,
    gh: PathBuf,
    implementer: Scripted,
    reviewer: Scripted,
    settings: RunSettings,
    /// Raised by the work itself once the run reaches this state, as a person's stop would be.
    stop_at: Option<State>,
    /// Whether yw's hooks ran for the run.
    hooks: bool,
}

impl Factory {
    fn new(implementer: &str, reviewer: &str, rounds: u32) -> Self {
        let bench = Bench::new();
        let tools = bench.dir.path().join("tools");
        fs::create_dir(&tools).unwrap();
        let gh = tools.join("gh");
        fs::write(&gh, GH).unwrap();
        Command::new("chmod").arg("+x").arg(&gh).status().unwrap();
        let logs = bench.dir.path().join("agents");
        let settings = RunSettings::parse(&format!(
            "[run]\nrounds = {rounds}\ncommands = [\"cargo fmt\"]\n[[run.checks]]\nname = \"tests\"\ncommand = \"grep -q skip_zero refund.rs\"\n"
        ))
        .unwrap();
        Self {
            implementer: Scripted::new(logs.join("implementer"), implementer),
            reviewer: Scripted::new(logs.join("reviewer"), reviewer),
            bench,
            gh,
            settings,
            stop_at: None,
            hooks: true,
        }
    }

    /// The run's work, from its tree to where it stops.
    fn work(&self) -> Progress {
        self.work_with(|_| {})
    }

    fn work_with(&self, checkpoint: impl FnMut(&Progress)) -> Progress {
        let place = self
            .bench
            .trees
            .make(&key("r-1"), &branch(), &self.settings.base)
            .unwrap();
        let run = Run::new(key("r-1"), ItemId(42), self.settings.limits)
            .after(Step::Prepared(place), Spent::default())
            .unwrap();
        let progress = Progress {
            run,
            session: None,
            summary: String::new(),
            assumptions: Vec::new(),
            reply: String::new(),
            title: String::new(),
        };
        self.go_on(progress, checkpoint)
    }

    /// The run's work from where `progress` stands to where it stops.
    fn go_on(&self, progress: Progress, mut checkpoint: impl FnMut(&Progress)) -> Progress {
        let own = |name: &str| std::env::var_os(name);
        let grace = Duration::from_secs(1);
        let stop = Arc::new(AtomicBool::new(false));
        let agents = Agents::new(Environment::new(&own, &[]), grace, Arc::clone(&stop));
        let checker = Checker::new(Environment::new(&own, &[]), grace, Arc::clone(&stop))
            .trying_again_after(vec![Duration::from_millis(10); 2]);
        let base = self.bench.trees.forge_branch(&self.settings.base).unwrap();
        let forge = fixture_forge(&self.gh, &self.bench.checkout, base);
        let publisher = Publisher::new(&self.bench.trees, &forge);
        let records = self.bench.dir.path().join("records");
        if self.hooks {
            fs::create_dir_all(&records).unwrap();
            fs::write(self.implementer.log.join("hooks"), "").unwrap();
        }
        let rounds = Rounds {
            agents: &agents,
            checker: &checker,
            trees: &self.bench.trees,
            publisher: &publisher,
            implementer: &self.implementer,
            reviewer: &self.reviewer,
            settings: &self.settings,
            records: &records,
            stop: &stop,
        };
        let item = ItemBrief {
            id: ItemId(42),
            title: "Skip refunds of zero",
            text: "Refunds of zero are charged.",
            files: None,
        };
        rounds
            .work(&item, progress, &mut |progress| {
                checkpoint(progress);
                if Some(progress.run.state()) == self.stop_at.as_ref() {
                    stop.store(true, Ordering::Relaxed);
                }
                Ok(())
            })
            .unwrap()
    }

    fn body(&self) -> Option<String> {
        fs::read_to_string(self.gh.with_file_name("body")).ok()
    }

    fn tree(&self) -> PathBuf {
        self.bench.dir.path().join("runs/r-1")
    }
}

fn published() -> State {
    State::WaitingForPerson(PrRef::parse("acme/widgets#7").unwrap())
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

/// `command`, once the machine is well again; until then it says that the work is not at fault.
fn on_a_sick_machine(factory: &Factory, name: &str, command: &str) -> (CheckCommand, PathBuf) {
    let well = factory.bench.dir.path().join("well");
    let command = format!("[ -e '{}' ] || exit 75; {command}", well.display());
    (
        CheckCommand {
            name: name.to_owned(),
            command,
        },
        well,
    )
}

#[test]
fn checks_the_machine_holds_up_are_run_again_later_on_the_same_work() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    let (tests, well) = on_a_sick_machine(&factory, "tests", "grep -q skip_zero refund.rs");
    factory.settings.checks = vec![tests];
    let mut held_up = factory.work();
    assert_eq!(*held_up.run.state(), State::Checking);
    assert!(held_up.run.held_up().unwrap().contains("'tests'"));

    fs::write(well, "").unwrap();
    held_up.run.go_on();
    let progress = factory.go_on(held_up, |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(factory.implementer.calls(), 1);
}

#[test]
fn a_command_held_up_before_the_push_costs_no_second_review() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    let (gate, well) = on_a_sick_machine(&factory, "gate", "true");
    factory.settings.before_push = vec![gate];
    let mut held_up = factory.work();
    assert_eq!(*held_up.run.state(), State::Publishing);
    assert_eq!(factory.body(), None);

    fs::write(well, "").unwrap();
    held_up.run.go_on();
    let progress = factory.go_on(held_up, |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(factory.reviewer.calls(), 1);
}

#[test]
fn approved_work_is_published_with_what_was_done_and_how_it_was_checked() {
    let factory = Factory::new(RIGHT, APPROVE, 2);
    let progress = factory.work();
    assert_eq!(*progress.run.state(), published());
    assert_eq!(progress.run.fixes(), 0);
    assert_eq!(progress.run.spent().cost(), Some(Money::from_micros(2000)));

    let first = factory.implementer.prompt(1);
    assert!(first.contains("Refunds of zero are charged."));
    assert!(
        first.contains("- `grep -q skip_zero refund.rs`\n- `cargo fmt`"),
        "{first}"
    );
    assert!(
        factory
            .reviewer
            .prompt(1)
            .contains("+fn refund() { skip_zero() }"),
        "{}",
        factory.reviewer.prompt(1)
    );
    let body = factory.body().unwrap();
    assert!(body.contains("Checked commit"), "{body}");
    assert!(body.contains("1 required checks passed"), "{body}");
    assert_eq!(
        git(
            &factory.bench.remote,
            &["log", "-1", "--format=%s", "alice/42-refund"]
        ),
        "Work item 42"
    );
}

#[test]
fn work_that_fails_its_checks_goes_back_to_the_same_session() {
    let factory = Factory::new(WRONG_THEN_RIGHT, APPROVE, 2);
    let progress = factory.work();
    assert_eq!(*progress.run.state(), published());
    assert_eq!(progress.run.fixes(), 1);
    assert_eq!(factory.reviewer.calls(), 1);
    assert_eq!(factory.implementer.session(1), "");
    assert_eq!(factory.implementer.session(2), "s-1");
    assert!(factory.implementer.prompt(2).contains("## tests"));
}

#[test]
fn an_agent_that_breaks_off_goes_on_in_its_session_with_what_it_had_changed() {
    let factory = Factory::new(
        &format!(
            "1) echo 'fn refund() {{' > refund.rs; echo '{BROKE_OFF}' ;;\n\
             *) echo 'skip_zero() }}' >> refund.rs; echo 'Skipped refunds of zero.' ;;"
        ),
        APPROVE,
        0,
    );
    let progress = factory.work();
    assert_eq!(*progress.run.state(), published());
    assert_eq!(factory.implementer.session(2), "s-1");
    assert!(factory.implementer.prompt(2).contains("broke off"));
    assert!(
        factory
            .implementer
            .prompt(2)
            .contains("Refunds of zero are charged.")
    );
    assert_eq!(
        read(&factory.tree().join("refund.rs")),
        "fn refund() {\nskip_zero() }\n"
    );
}

#[test]
fn work_the_reviewer_sends_back_is_fixed_then_reviewed_again() {
    let factory = Factory::new(RIGHT, &format!("1) {REVISE}\n{APPROVE}"), 2);
    let progress = factory.work();
    assert_eq!(*progress.run.state(), published());
    assert_eq!(progress.run.fixes(), 1);
    assert_eq!(factory.reviewer.calls(), 2);
    assert_eq!(factory.implementer.session(2), "s-1");
    assert!(
        factory
            .implementer
            .prompt(2)
            .contains("- `refund.rs:1`: name the rule")
    );
}

#[test]
fn work_still_sent_back_when_the_rounds_are_spent_opens_nothing_and_keeps_its_branch() {
    let factory = Factory::new(
        "1) echo 'fn refund() { skip_zero() }' > refund.rs ;;\n*) echo '// zero is free' >> refund.rs ;;",
        &format!("*) {REVISE}"),
        1,
    );
    let progress = factory.work();
    assert_eq!(*progress.run.state(), State::Failed(Failure::NoRoundsLeft));
    assert_eq!(factory.reviewer.calls(), 2);
    assert_eq!(factory.body(), None);
    assert_eq!(
        git(
            &factory.bench.checkout,
            &["log", "-1", "--format=%s", "alice/42-refund"]
        ),
        "Address review findings"
    );
}

#[test]
fn a_review_in_the_wrong_shape_is_no_approval() {
    let factory = Factory::new(RIGHT, "*) echo 'Looks good to me.' ;;", 2);
    let progress = factory.work();
    assert_eq!(*progress.run.state(), State::Failed(Failure::AgentFailed));
    assert_eq!(factory.body(), None);
}

#[test]
fn a_reviewer_that_changes_the_work_ends_the_run_and_its_change_is_undone() {
    let factory = Factory::new(
        RIGHT,
        r#"*) echo '// approved' >> refund.rs; touch planted.rs; echo '{"verdict":"approve","findings":[]}' ;;"#,
        2,
    );
    let progress = factory.work();
    assert_eq!(
        *progress.run.state(),
        State::Failed(Failure::ReviewerChangedTheWork)
    );
    assert_eq!(factory.body(), None);
    assert_eq!(
        read(&factory.tree().join("refund.rs")),
        "fn refund() { skip_zero() }\n"
    );
    assert!(!factory.tree().join("planted.rs").exists());
}

#[test]
fn work_that_asks_waits_for_the_answer_with_nothing_checked() {
    let asking = r#"*) echo '{"summary":"","assumptions":[],"questions":["Is a refund of zero charged a fee?"]}' ;;"#;
    let factory = Factory::new(asking, APPROVE, 2);
    let progress = factory.work();
    let State::WaitingForAnswer(questions) = progress.run.state() else {
        panic!("{:?}", progress.run.state())
    };
    assert_eq!(questions.all(), ["Is a refund of zero charged a fee?"]);
    assert_eq!(progress.run.checks(), None);
    assert_eq!(progress.run.fixes(), 0);
    assert_eq!(
        progress.session.map(|session| session.id),
        Some("s-1".to_owned())
    );
    assert_eq!(factory.reviewer.calls(), 0);
}

#[test]
fn a_stop_between_two_pieces_of_work_starts_no_other() {
    let mut factory = Factory::new(RIGHT, APPROVE, 2);
    // Publishing runs no command a stop could end, so only the stop between the steps keeps the
    // pull request from being opened.
    factory.stop_at = Some(State::Publishing);
    let progress = factory.work();
    assert_eq!(*progress.run.state(), State::Stopped);
    assert_eq!(factory.reviewer.calls(), 1);
    assert_eq!(factory.body(), None);
}

#[test]
fn work_done_without_yws_hooks_ends_the_run_saying_how_to_give_them() {
    let mut factory = Factory::new(RIGHT, APPROVE, 2);
    factory.hooks = false;
    let progress = factory.work();
    assert_eq!(
        *progress.run.state(),
        State::Failed(Failure::Broken(
            "The scripted agent worked without yw's hooks, so nothing kept it out of the areas \
             others hold. Give the script yw's hooks."
                .to_owned()
        ))
    );
    assert_eq!(factory.reviewer.calls(), 0);
}
