//! A run's rounds with scripts in place of the agents and of `gh`, and real git and checks.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::item::{FileKind, FileName, SendingKey};
use yw_domain::review::PrRef;
use yw_domain::run::words::{RunWords, SaidToRun, WordPicture, WordPictures};
use yw_extension_host::Finder;
use yw_run::sessions::{PutOff, RunSessions, SessionContext, SessionNumber, WhyPutOff};
use yw_run::{
    AgentIsolation, AgentIsolationError, AgentKind, AgentProgram, AgentSession, Answer, Exit,
    Failure, FilesAtHand, Invocation, ItemBrief, Limits, Money, Order, Pipeline, Report, Run, Said,
    Spent, State, Step, TakenUp, Work, read_report, read_review,
};
use yw_run_local::{
    Agent, AgentEnvironments, Agents, CheckCommand, Checker, Environment, Extensions, HOOKS_SEEN,
    Heard, Progress, Publisher, Rounds, RunFile, RunSettings, Stage, StageEvent, StageMetric,
    WordPictureFiles, Words,
};

use crate::extensions::finder;
use crate::publish::{GH, fixture_forge};
use crate::trees::{Bench, branch, git, key};

#[path = "round_answers.rs"]
mod round_answers;

#[path = "round_environments.rs"]
mod round_environments;

#[path = "round_evidence.rs"]
mod round_evidence;

#[path = "round_extensions.rs"]
mod round_extensions;

#[path = "round_merges.rs"]
mod round_merges;

#[path = "round_requests.rs"]
mod round_requests;

#[path = "round_returns.rs"]
mod round_returns;

#[path = "round_returns_to_others.rs"]
mod round_returns_to_others;

#[path = "round_returns_gone_on.rs"]
mod round_returns_gone_on;

#[path = "round_sessions.rs"]
mod round_sessions;

#[path = "round_steps.rs"]
mod round_steps;

#[path = "views.rs"]
mod views;

/// An agent that runs a script, numbering its calls and keeping each prompt, the session it was told
/// to go on with, the kind of its work, the folders it may read and its `LOG_LEVEL` in `log`. It
/// answers what the script printed: as a review when it was asked for one. Each call costs a thousandth
/// of a dollar.
struct Scripted {
    name: &'static str,
    log: PathBuf,
    script: String,
    /// What it tells of its session after each call: how much of 200 tokens that takes, and how many
    /// times it was shortened. It tells nothing after a call that has none here.
    sizes: Vec<(Option<u64>, u32)>,
    /// How many tokens it tells of each call.
    tokens: Option<u64>,
    /// Whether it is kept apart from the person's own setup.
    kept_apart: bool,
    /// What each of its sessions cost so far, by its id, where it counts that. It tells no other cost then,
    /// so what a call cost is what it adds to the cost that the run knew of.
    sessions: Option<Mutex<BTreeMap<String, u64>>>,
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
             cat > \"$log/prompt-$n\"\necho \"$1\" > \"$log/session-$n\"\necho \"$2\" > \"$log/work-$n\"\necho \"$3\" > \"$log/readable-$n\"\necho \"$LOG_LEVEL\" > \"$log/level-$n\"\ncase $n in\n{cases}\nesac\n",
            log.display(),
            proof.display()
        );
        Self {
            name: "The scripted agent",
            log,
            script,
            sizes: Vec::new(),
            tokens: None,
            kept_apart: false,
            sessions: None,
        }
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
        self.told(&format!("session-{call}"))
    }

    /// What it was allowed to do.
    fn work(&self, call: u32) -> String {
        self.told(&format!("work-{call}"))
    }

    /// The folders outside its tree that it was let read, one in a line.
    fn readable(&self, call: u32) -> String {
        self.told(&format!("readable-{call}"))
    }

    /// What its variable `LOG_LEVEL` held; empty when it had none.
    fn log_level(&self, call: u32) -> String {
        self.told(&format!("level-{call}"))
    }

    fn told(&self, name: &str) -> String {
        fs::read_to_string(self.log.join(name))
            .unwrap()
            .trim()
            .to_owned()
    }

    /// The session that the call for `order` was in, and what the call cost.
    fn billed(&self, order: &Order<'_>) -> (AgentSession, Money) {
        const A_CALL: u64 = 1000;
        let Some(sessions) = &self.sessions else {
            let (id, cost) = ("s-1".to_owned(), None);
            return (AgentSession { id, cost }, Money::from_micros(A_CALL));
        };
        let known = order.work.session();
        let id = known.map_or_else(|| format!("s-{}", self.calls()), |known| known.id.clone());
        let mut sessions = sessions.lock().unwrap();
        let all = sessions.entry(id.clone()).or_default();
        *all += A_CALL;
        let before = known.and_then(|known| known.cost).map_or(0, Money::micros);
        let cost = Some(Money::from_micros(*all));
        let session = AgentSession { id, cost };
        (session, Money::from_micros(*all - before))
    }
}

impl AgentKind for Scripted {
    fn name(&self) -> &'static str {
        self.name
    }

    fn command(&self) -> &'static str {
        "sh"
    }
}

impl AgentProgram for Scripted {
    fn variables(&self) -> &'static [&'static str] {
        &[]
    }

    fn isolation(
        &self,
        _directory: &Path,
        lookup: &dyn Fn(&str) -> Option<OsString>,
        _timeout: Duration,
    ) -> Result<Option<AgentIsolation>, AgentIsolationError> {
        Ok(self.kept_apart.then(|| AgentIsolation {
            program: "/bin/sh".into(),
            identity: "apart".to_owned(),
            environment: vec![("PATH".to_owned(), lookup("PATH").unwrap())],
            unchanged: Box::new(|| Ok(())),
        }))
    }

    fn invocation(&self, order: &Order<'_>, _options: &[&'static str]) -> Invocation {
        let session = order.work.session().map(|session| session.id.clone());
        let work = match order.work {
            Work::Implement { .. } => "implement",
            Work::Answer { .. } => "answer",
            Work::Review => "review",
        };
        let readable = order.readable.iter();
        let readable = readable.map(|folder| folder.to_string_lossy());
        Invocation {
            program: "sh".to_owned(),
            arguments: vec![
                "-c".into(),
                self.script.clone().into(),
                "agent".into(),
                session.unwrap_or_default().into(),
                work.into(),
                readable.collect::<Vec<_>>().join("\n").into(),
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
            Work::Implement { .. } | Work::Answer { .. } if exit.stdout.trim() == BROKE_OFF => {
                Said::Broken(BROKE_OFF.to_owned())
            }
            Work::Implement { .. } | Work::Answer { .. } => read_report(exit.stdout.trim())
                .unwrap_or_else(|_| {
                    Said::Done(Report {
                        summary: exit.stdout.clone(),
                        ..Report::default()
                    })
                }),
        };
        let told = usize::try_from(self.calls() - 1).unwrap();
        let (used, shortened) = self.sizes.get(told).copied().unwrap_or_default();
        let (session, cost) = self.billed(order);
        Answer {
            session: Some(session),
            cost: Some(cost),
            tokens: self.tokens,
            context: used.map(|used| SessionContext::new(used.into(), 200.into()).unwrap()),
            shortened,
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

/// What the person who runs it says, once the run comes to a state. That the run wrote it down is
/// lost on the way the first time, as when its process ends right after.
#[derive(Default)]
struct Desk {
    says: RefCell<Option<(State, SaidToRun)>>,
    /// How many times the run comes to that state before they say it.
    later: Cell<u32>,
    waits: RefCell<Option<SaidToRun>>,
    lost: Cell<bool>,
    /// Why the machine cannot do what is asked for with the words that wait, while it cannot.
    unfit: Cell<Option<WhyPutOff>>,
    /// Raised while the run asks what they said, as by a person who stops it just then.
    stops: RefCell<Option<Arc<AtomicBool>>>,
}

impl Desk {
    fn says_at(&self, state: State, text: &str) {
        self.says_with(state, text, WordPictures::default());
    }

    fn says_with(&self, state: State, text: &str, pictures: WordPictures) {
        let said = SaidToRun {
            pictures,
            ..words(text)
        };
        self.says.replace(Some((state, said)));
    }

    fn comes_to(&self, state: &State) {
        let mut says = self.says.borrow_mut();
        if says.as_ref().is_none_or(|(at, _)| at != state) {
            return;
        }
        if let Some(later) = self.later.get().checked_sub(1) {
            self.later.set(later);
        } else {
            self.waits.replace(says.take().map(|(_, said)| said));
        }
    }
}

/// `text` as its person says it, with nothing beside it.
fn words(text: &str) -> SaidToRun {
    SaidToRun {
        key: SendingKey::parse("w-1").unwrap(),
        text: RunWords::parse(text).unwrap(),
        pictures: WordPictures::default(),
        wish: None,
    }
}

impl Words for Desk {
    fn waiting(&self, _run: &Run, _sessions: Option<&RunSessions>) -> Heard {
        let Some(said) = self.waits.borrow().clone() else {
            return Heard::Nothing;
        };
        if let Some(stop) = &*self.stops.borrow() {
            stop.store(true, Ordering::Relaxed);
        }
        match self.unfit.get() {
            Some(why) => Heard::PutOff(PutOff { key: said.key, why }),
            None => Heard::Said(said),
        }
    }

    fn written_down(&self, key: &SendingKey) {
        if self.lost.replace(true) {
            self.waits.borrow_mut().take_if(|said| said.key == *key);
        }
    }
}

struct Factory {
    bench: Bench,
    gh: PathBuf,
    implementer: Scripted,
    reviewer: Scripted,
    settings: RunSettings,
    /// What finds the extensions.
    finder: Finder,
    /// What the agents are given.
    given: AgentEnvironments,
    /// What the terminal has beside the variables of the test itself.
    terminal: Vec<(&'static str, &'static str)>,
    /// Raised by the work itself once the run reaches this state, as a person's stop would be.
    stop_at: Option<State>,
    /// Whether the person stops the run while it asks what they said.
    stops_when_asked: bool,
    /// Whether yw's hooks ran for the run.
    hooks: bool,
    desk: Desk,
    /// The commit its work begins at, when it has a pull request already.
    began_at: Option<CommitSha>,
    shown: Option<CommitSha>,
    /// The files of its item.
    files: Option<FilesAtHand>,
    /// The stages of its work as they ended, for one whose publication is left to others.
    stages: Option<RefCell<Vec<StageMetric>>>,
}

impl Factory {
    fn new(implementer: &str, reviewer: &str, rounds: u32) -> Self {
        let bench = Bench::new();
        let tools = bench.dir.path().join("tools");
        fs::create_dir(&tools).unwrap();
        let gh = tools.join("gh");
        fs::write(&gh, GH).unwrap();
        make_executable(&gh);
        let logs = bench.dir.path().join("agents");
        let file = RunFile::parse(&format!(
            "[run]\nrounds = {rounds}\ncommands = [\"cargo fmt\"]\n[[run.checks]]\nname = \"tests\"\ncommand = \"grep -q skip_zero refund.rs\"\n"
        ));
        let settings = file.unwrap().settings;
        Self {
            implementer: Scripted::new(logs.join("implementer"), implementer),
            reviewer: Scripted::new(logs.join("reviewer"), reviewer),
            bench,
            gh,
            settings,
            finder: finder("1"),
            given: AgentEnvironments::default(),
            terminal: Vec::new(),
            stop_at: None,
            stops_when_asked: false,
            hooks: true,
            desk: Desk::default(),
            began_at: None,
            shown: None,
            files: None,
            stages: None,
        }
    }

    /// Has the check named "tests" run `command` too, once its own passes.
    fn also_checks_by(&mut self, command: &str) {
        let tests = self.settings.checks[0].command().unwrap();
        let tests = CheckCommand {
            command: format!("{} && {command}", tests.command),
            ..tests.clone()
        };
        self.settings.checks[0] = tests.into();
    }

    /// The run's work, from its tree to where it stops.
    fn work(&self) -> Progress {
        self.work_with(|_| {})
    }

    fn work_with(&self, checkpoint: impl FnMut(&Progress)) -> Progress {
        self.go_on(self.prepared(Pipeline::feature()), checkpoint)
    }

    /// A run that follows `pipeline`, with its tree made ready.
    fn prepared(&self, pipeline: &Pipeline) -> Progress {
        let place = self
            .bench
            .trees
            .make(&key("r-1"), &branch(), &self.settings.base)
            .unwrap();
        let run = Run::new(key("r-1"), ItemId(42), self.settings.limits)
            .following(pipeline.clone())
            .after(Step::Prepared(place), Spent::default())
            .unwrap();
        Progress::of(run)
    }

    /// The run's work from where `progress` stands to where it stops.
    fn go_on(&self, progress: Progress, mut checkpoint: impl FnMut(&Progress)) -> Progress {
        let terminal = &self.terminal;
        let own = |name: &str| {
            let here = terminal.iter().find(|(known, _)| *known == name);
            here.map_or_else(|| std::env::var_os(name), |(_, value)| Some(value.into()))
        };
        let variables = &self.settings.variables;
        let grace = Duration::from_secs(1);
        let stop = Arc::new(AtomicBool::new(false));
        if self.stops_when_asked {
            self.desk.stops.replace(Some(Arc::clone(&stop)));
        }
        let agents = Agents::new(Environment::new(&own, variables), grace, Arc::clone(&stop));
        let checker = Checker::new(Environment::new(&own, variables), grace, Arc::clone(&stop))
            .trying_again_after(vec![Duration::from_millis(10); 2]);
        let extensions =
            Extensions::find(&self.settings, &self.bench.trees, &self.finder, &[], &own).unwrap();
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
            publisher: Some(&publisher),
            implementer: Agent {
                program: &self.implementer,
                environment: &self.given.implementer,
            },
            reviewer: Agent {
                program: &self.reviewer,
                environment: &self.given.reviewer,
            },
            settings: &self.settings,
            extensions: &extensions,
            project: "acme/widgets",
            records: &records,
            stop: &stop,
            words: &self.desk,
            began_at: self.began_at.as_ref(),
            shown: self.shown.as_ref(),
            pull_there: None,
            home: Path::new("/home/alice"),
        };
        let item = ItemBrief {
            id: ItemId(42),
            title: "Skip refunds of zero",
            text: "Refunds of zero are charged.",
            files: self.files.as_ref(),
        };
        let mut checkpoint = |progress: &Progress| {
            checkpoint(progress);
            self.desk.comes_to(progress.run.state());
            if Some(progress.run.state()) == self.stop_at.as_ref() {
                stop.store(true, Ordering::Relaxed);
            }
            Ok(())
        };
        let ended = if let Some(stages) = &self.stages {
            rounds.work_for_publication(&item, progress, &[], &mut |progress, event| {
                if let Some(StageEvent::Finished(metric)) = event {
                    stages.borrow_mut().push(metric);
                }
                checkpoint(progress)
            })
        } else {
            rounds.work(&item, progress, &mut checkpoint)
        };
        ended.unwrap()
    }

    /// A picture for the words of its person, whose copy is on this machine: the picture, and where
    /// an agent finds the copy.
    fn copied_picture(&self) -> (WordPictures, PathBuf) {
        let picture = WordPicture {
            key: SendingKey::parse("p-1").unwrap(),
            name: FileName::parse("cart.png").unwrap(),
            kind: FileKind::Png,
            size: 3,
        };
        let copies = WordPictureFiles::beside(&self.bench.dir.path().join("records"));
        copies.put(&picture, b"one").unwrap();
        let copy = copies.file(&picture).unwrap();
        // The test's own directory is deleted with the copy in it.
        let folder = copies.folder().unwrap();
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).unwrap();
        (WordPictures::new(vec![picture]).unwrap(), copy)
    }

    fn body(&self) -> Option<String> {
        fs::read_to_string(self.gh.with_file_name("body")).ok()
    }

    fn tree(&self) -> PathBuf {
        self.bench.dir.path().join("runs/r-1")
    }

    /// Somebody adds a commit of their own to the work.
    fn somebody_commits(&self) {
        let tree = self.tree();
        fs::write(tree.join("extra.rs"), "fn extra() {}\n").unwrap();
        git(&tree, &["add", "extra.rs"]);
        let no_hooks = "core.hooksPath=/dev/null";
        git(
            &tree,
            &["-c", no_hooks, "commit", "-m", "Add another change"],
        );
    }
}

fn make_executable(file: &Path) {
    let made = Command::new("chmod").arg("+x").arg(file).status();
    assert!(made.unwrap().success());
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
            on: None,
        },
        well,
    )
}

#[test]
fn checks_the_machine_holds_up_are_run_again_later_on_the_same_work() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    let (tests, well) = on_a_sick_machine(&factory, "tests", "grep -q skip_zero refund.rs");
    factory.settings.checks = vec![tests.into()];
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
fn the_stage_of_an_agent_names_the_program_that_this_one_worked_in() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    factory.reviewer.name = "Another program";
    factory.stages = Some(RefCell::default());
    let progress = factory.work();
    assert_eq!(*progress.run.state(), State::Publishing);
    let stages = factory.stages.take().unwrap().into_inner();
    let programs: Vec<_> = stages
        .iter()
        .map(|stage| (stage.stage, stage.program.as_deref()))
        .collect();
    let wanted = [
        (Stage::Implementing, Some("The scripted agent")),
        (Stage::Checking, None),
        (Stage::Reviewing, Some("Another program")),
    ];
    assert_eq!(programs, wanted);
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

/// An agent that changes its work again when it is asked a second time.
const RIGHT_THEN_THE_BUTTON: &str = "1) echo 'fn refund() { skip_zero() }' > refund.rs; echo 'Skipped refunds of zero.' ;;\n\
     *) echo '// one button' >> refund.rs; echo 'Kept the button.' ;;";

#[test]
fn work_changed_as_a_person_said_during_its_review_is_reviewed_again() {
    let factory = Factory::new(RIGHT_THEN_THE_BUTTON, APPROVE, 0);
    factory.desk.later.set(1);
    factory
        .desk
        .says_at(State::Reviewing, "Keep the old button.");
    let progress = factory.work();
    assert_eq!(*progress.run.state(), published());
    assert_eq!(
        (factory.implementer.calls(), factory.reviewer.calls()),
        (2, 2)
    );
    assert!(!factory.reviewer.prompt(1).contains("+// one button"));
    assert!(factory.reviewer.prompt(2).contains("+// one button"));
}

#[test]
fn what_a_person_says_waits_once_no_agent_may_start_and_the_approved_work_is_published() {
    let mut factory = Factory::new(RIGHT_THEN_THE_BUTTON, APPROVE, 0);
    factory.settings.limits =
        Limits::new(time::Duration::hours(1), 0, Some(Money::from_micros(2000))).unwrap();
    factory.desk.later.set(1);
    factory
        .desk
        .says_at(State::Reviewing, "Keep the old button.");
    let progress = factory.work();
    assert_eq!(*progress.run.state(), published());
    assert_eq!(factory.implementer.calls(), 1);
    assert_eq!(progress.run.told(), []);
    assert!(factory.desk.waits.borrow().is_some());
}

#[test]
fn a_run_stopped_while_it_asks_leaves_what_was_said_where_it_waits() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    factory.stops_when_asked = true;
    factory
        .desk
        .says_at(State::Checking, "Keep the old button.");
    let progress = factory.work();
    assert_eq!(*progress.run.state(), State::Stopped);
    assert_eq!(progress.run.told(), []);
    assert!(factory.desk.waits.borrow().is_some());
}

#[test]
fn a_question_on_a_published_run_is_answered_in_a_tree_made_ready_again_and_changes_nothing() {
    let mut factory = Factory::new(
        "1) echo 'fn refund() { skip_zero() }' > refund.rs; echo 'Skipped refunds of zero.' ;;\n\
         *) echo '{\"summary\":\"Nothing.\",\"assumptions\":[],\"questions\":[],\"reply\":\"The button had no use.\"}' ;;",
        APPROVE,
        0,
    );
    let mut progress = factory.work();
    assert_eq!(*progress.run.state(), published());
    let ready = factory.bench.dir.path().join("ready");
    factory.settings.prepare = vec![CheckCommand {
        name: "dependencies".to_owned(),
        command: format!(
            "grep -q skip_zero refund.rs && echo ready >> '{}'",
            ready.display()
        ),
        on: None,
    }];
    let head = CommitSha::parse(&git(&factory.tree(), &["rev-parse", "HEAD"])).unwrap();
    factory.began_at = Some(head);
    let place = progress.run.workplace().unwrap().clone();
    let why = words("Why is the button gone?");
    progress.run = progress
        .run
        .after(
            Step::TakenUp(Box::new(TakenUp {
                place,
                said: Some(why.clone()),
                brings: None,
                goes_back: None,
                as_it_is: None,
            })),
            Spent::default(),
        )
        .unwrap();

    let progress = factory.go_on(progress, |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(progress.run.unfinished(), None);
    assert_eq!(progress.run.heard(), [why]);
    assert_eq!(progress.reply, "The button had no use.");
    assert_eq!(progress.summary.trim(), "Skipped refunds of zero.");
    assert_eq!(
        (factory.implementer.calls(), factory.reviewer.calls()),
        (2, 1)
    );
    assert_eq!(read(&ready), "ready\n");
}

#[test]
fn what_a_person_says_is_worked_on_once_before_the_review_which_is_told_of_it() {
    let factory = Factory::new(RIGHT_THEN_THE_BUTTON, APPROVE, 0);
    factory
        .desk
        .says_at(State::Reviewing, "Keep the old button.");
    let progress = factory.work();
    assert_eq!(*progress.run.state(), published());
    assert_eq!(
        (factory.implementer.calls(), factory.reviewer.calls()),
        (2, 1)
    );
    assert_eq!(factory.implementer.session(2), "s-1");
    let told = factory.implementer.prompt(2);
    assert_eq!(told.matches("Keep the old button.").count(), 1, "{told}");
    let review = factory.reviewer.prompt(1);
    assert_eq!(
        review.matches("Keep the old button.").count(),
        1,
        "{review}"
    );
    assert!(review.contains("+// one button"), "{review}");
    assert!(factory.desk.waits.borrow().is_none());
    let records = fs::read_dir(factory.bench.dir.path().join("records")).unwrap();
    let of_the_agent = records
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.contains("implementing"));
    assert_eq!(of_the_agent.count(), 2, "each round keeps its own records");
}

#[test]
fn a_picture_of_what_a_person_said_can_be_looked_at_by_both_agents_in_every_round_from_then_on() {
    let works = format!("{RIGHT_THEN_THE_BUTTON}\n");
    let factory = Factory::new(&works, &format!("1) {REVISE}\n{APPROVE}"), 1);
    let (pictures, copy) = factory.copied_picture();
    factory
        .desk
        .says_with(State::Reviewing, "Put it there.", pictures);
    let progress = factory.work();
    assert_eq!(*progress.run.state(), published());
    let (implementer, reviewer) = (&factory.implementer, &factory.reviewer);
    assert_eq!((implementer.calls(), reviewer.calls()), (3, 2));

    let named = format!("- {}: cart.png\n", copy.display());
    for prompt in [
        implementer.prompt(2),
        reviewer.prompt(1),
        reviewer.prompt(2),
    ] {
        assert_eq!(prompt.matches(&named).count(), 1, "{prompt}");
    }
    let folder = copy.parent().unwrap().to_string_lossy();
    assert_eq!(implementer.readable(1), "", "nothing was said yet");
    for readable in [
        implementer.readable(2),
        // The session still knows the picture, though this round is about the review.
        implementer.readable(3),
        reviewer.readable(1),
        reviewer.readable(2),
    ] {
        assert_eq!(readable, folder);
    }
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
    assert_eq!((factory.reviewer.calls(), progress.reviews), (2, 2));
    assert_eq!(factory.implementer.session(2), "s-1");
    assert!(
        factory
            .implementer
            .prompt(2)
            .contains("- `refund.rs:1`: name the rule")
    );
}

/// An agent's answer that says why the change is made and what it brings.
const TELLS_WHY: &str = r#"echo '{"title":"Skip refunds of zero","why":"They cost a fee.","changes":["Refunds of zero are free."],"summary":"Skipped them.","assumptions":[],"questions":[],"reply":""}'"#;

#[test]
fn a_commit_bears_the_title_of_the_item_when_the_implementers_names_a_directory_of_the_machine() {
    let said = TELLS_WHY.replace("Skip refunds of zero", "修复/home/alice/refund.rs");
    let mut factory = Factory::new(
        &format!("*) echo 'fn refund() {{ skip_zero() }}' > refund.rs; {said} ;;"),
        APPROVE,
        0,
    );
    factory.settings.describe = true;
    assert_eq!(*factory.work().run.state(), published());
    assert_eq!(
        git(
            &factory.bench.remote,
            &["log", "-1", "--format=%s", "alice/42-refund"]
        ),
        "Skip refunds of zero"
    );
}

#[test]
fn an_answer_that_tells_no_why_and_no_changes_clears_what_an_earlier_one_told() {
    let factory = Factory::new(
        &format!(
            "1) echo 'fn refund() {{ skip_zero() }}' > refund.rs; {TELLS_WHY} ;;\n*) echo 'Named the rule.' ;;"
        ),
        &format!("1) {REVISE}\n{APPROVE}"),
        1,
    );
    let mut told = Vec::new();
    let progress = factory.work_with(|progress| {
        if *progress.run.state() == State::Reviewing {
            told.push((progress.why.clone(), progress.changes.clone()));
        }
    });
    assert_eq!(*progress.run.state(), published());
    let first = (
        "They cost a fee.".to_owned(),
        vec!["Refunds of zero are free.".to_owned()],
    );
    assert_eq!(told.first(), Some(&first));
    assert_eq!(progress.summary, "Named the rule.\n");
    assert_eq!((progress.why, progress.changes), Default::default());
}

#[test]
fn a_run_remembers_whether_its_implementer_was_given_a_template_through_later_rounds() {
    for (asked_for, exists, given) in [
        (true, true, true),
        (true, false, false),
        (false, true, false),
    ] {
        let mut factory = Factory::new(RIGHT, &format!("1) {REVISE}\n{APPROVE}"), 1);
        factory.settings.pull_request.template = asked_for;
        if exists {
            let remote = &factory.bench.remote;
            fs::write(remote.join("pull_request_template.md"), "## Story\n").unwrap();
            git(remote, &["add", "."]);
            git(remote, &["commit", "-q", "-m", "A template"]);
        }
        let progress = factory.work();
        assert_eq!(factory.implementer.calls(), 2);
        assert_eq!(factory.implementer.prompt(1).contains("## Story"), given);
        assert_eq!(
            progress.by_template,
            Some(given),
            "{asked_for} and {exists}"
        );
    }
}

#[test]
fn a_journal_from_before_the_why_was_told_is_read_as_one_that_does_not_know() {
    let limits = RunFile::parse("[[run.checks]]\nname = \"tests\"\ncommand = \"true\"\n")
        .unwrap()
        .settings
        .limits;
    let run = Run::new(key("r-1"), ItemId(42), limits);
    let told = Progress {
        why: "They cost a fee.".to_owned(),
        changes: vec!["Refunds of zero are free.".to_owned()],
        by_template: Some(true),
        ..Progress::of(run.clone())
    };
    let mut written = serde_json::to_value(told).unwrap();
    for field in ["why", "changes", "by_template"] {
        assert!(written.as_object_mut().unwrap().remove(field).is_some());
    }
    let read: Progress = serde_json::from_value(written).unwrap();
    assert_eq!(read, Progress::of(run));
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
    assert_eq!(progress.reviews, 0);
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
    assert_eq!(
        questions.to_string(),
        "1. Is a refund of zero charged a fee?\n"
    );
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

/// How much the session a run works in takes, and how many times it was shortened.
fn size(progress: &Progress) -> (Option<u64>, u32) {
    let sessions = progress.sessions.as_ref().unwrap();
    let mut all = sessions.all().iter();
    let session = all
        .find(|session| session.number == sessions.current())
        .unwrap();
    let used = session.context.map(|context| context.used().into());
    (used, session.shortened)
}

#[test]
fn a_session_is_written_down_before_its_agent_starts_and_grows_with_that_agents_turns_alone() {
    let mut factory = Factory::new(&format!("1) echo '{BROKE_OFF}' ;;\n{RIGHT}"), APPROVE, 0);
    factory.implementer.sizes = vec![(Some(40), 0), (Some(50), 1)];
    factory.reviewer.sizes = vec![(Some(90), 7)];
    factory.settings.profile = Some("fast".parse().unwrap());
    factory.settings.implementer_profile.model = Some("one-large".to_owned());
    let mut told = Vec::new();
    let progress = factory.work_with(|progress| {
        let now = (factory.implementer.calls(), size(progress));
        if told.last() != Some(&now) {
            told.push(now);
        }
    });
    assert_eq!(*progress.run.state(), published());
    let grown = [(0, (None, 0)), (1, (Some(40), 0)), (2, (Some(50), 1))];
    assert_eq!(told, grown);
    let mut session = serde_json::to_value(progress.sessions).unwrap()["list"][0].take();
    assert!(session["began_at"].take().is_string());
    assert_eq!(
        session,
        serde_json::json!({
            "number": 1, "agents": "fast", "program": "The scripted agent", "model": "one-large",
            "began_at": null, "context": {"used": 50, "window": 200}, "shortened": 1,
        })
    );
}

#[test]
fn a_session_is_measured_though_its_run_refuses_what_came_of_the_turn() {
    let commits = "*) git add -A; git -c core.hooksPath=/dev/null commit -q --allow-empty -m Mine; echo 'Done.' ;;";
    for (script, kept_apart) in [(commits, false), (RIGHT, true)] {
        let mut factory = Factory::new(script, APPROVE, 0);
        factory.implementer.sizes = vec![(Some(40), 1)];
        // One that is kept apart is refused where yw's hooks left no sign.
        factory.implementer.kept_apart = kept_apart;
        factory.hooks = !kept_apart;
        let progress = factory.work();
        let state = progress.run.state();
        assert!(
            matches!(state, State::Failed(Failure::WorkChanged(_))),
            "{state:?}"
        );
        assert_eq!(size(&progress), (Some(40), 1), "{state:?}");
    }
}

#[test]
fn a_run_begun_by_a_yw_that_kept_no_sessions_gets_its_first_when_its_own_agent_starts_again() {
    let mut factory = Factory::new(RIGHT, &format!("1) {REVISE}\n{APPROVE}"), 1);
    factory.stop_at = Some(State::Reviewing);
    let mut older = None;
    factory.work_with(|progress| {
        if *progress.run.state() == State::Reviewing {
            older = Some(serde_json::to_value(progress).unwrap());
        }
    });
    let mut older = older.unwrap();
    assert!(older.as_object_mut().unwrap().remove("sessions").is_some());
    let older: Progress = serde_json::from_value(older).unwrap();
    assert_eq!(older.session.as_ref().unwrap().id, "s-1");

    factory.stop_at = None;
    let resumed = OffsetDateTime::now_utc();
    let progress = factory.go_on(older, |progress| {
        if *progress.run.state() == State::Reviewing && factory.reviewer.calls() == 0 {
            assert_eq!(progress.sessions, None, "a review begins none");
        }
    });
    assert_eq!(*progress.run.state(), published());
    assert_eq!(factory.implementer.session(2), "s-1");
    let sessions = progress.sessions.unwrap();
    assert_eq!(sessions.current(), SessionNumber::FIRST);
    assert!(sessions.all()[0].began_at >= resumed);
}

#[test]
fn a_run_whose_agent_no_report_can_name_works_on_and_tells_of_no_session() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    factory.implementer.name = "The scripted agent by a name that is too long";
    let progress = factory.work();
    assert_eq!(*progress.run.state(), published());
    assert_eq!(progress.sessions, None);
}
