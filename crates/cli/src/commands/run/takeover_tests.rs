//! Which agents a person can have go on with a run on this machine.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::os::unix::fs::PermissionsExt as _;

use serde_json::json;
use tempfile::TempDir;
use time::OffsetDateTime;

use yw_client::ClientOptions;
use yw_domain::item::SendingKey;
use yw_domain::run::agents::{AgentProgramName, RunAgent};
use yw_domain::run::sessions::WhyPutOff::{
    BranchesApart, CommitGone, FileInTheWay, NoAgents, NotReady, OthersCameIn, SubmoduleMoved,
    TooManySessions, TreeLocked,
};
use yw_domain::run::setup::RunRole;
use yw_domain::run::tools::VariableValue;
use yw_domain::run::turns::{GoBack, GoBackTo, TurnNumber};
use yw_domain::run::wishes::WordsWish;
use yw_domain::run::words::{RunWords, WordPictures};
use yw_run::Run;
use yw_run_local::{Obstacle, RunFile};

use super::*;
use crate::commands::run::sample::{after_turns, record, request, said};
use crate::output::Printer;

/// Every table of it is one an agent can be chosen by. None of the last two can work.
const FILE: &str = "[run.profiles.fast.implementer_profile]\nmodel = 'example-fast'\n\
    [run.profiles.strange]\nimplementer = 'nobody'\n\
    [run.profiles.odd.implementer_profile]\nreasoning_effort = 'nonesuch'\n\
    [[run.checks]]\nname = 'tests'\ncommand = 'true'\n";

/// A machine with one agent program, and a checkout whose run file is [`FILE`].
struct Machine {
    dir: TempDir,
    ctx: Context,
    proofs: RefCell<Proofs>,
}

impl Machine {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".git/yw")).unwrap();
        let program = dir.path().join(hosts::AGENT_PROGRAMS[0].1.command());
        fs::write(&program, "").unwrap();
        fs::set_permissions(program, fs::Permissions::from_mode(0o700)).unwrap();
        let path = dir.path().to_str().unwrap().to_owned();
        let ctx = Context::new(
            HashMap::from([("PATH".to_owned(), path)]),
            dir.path().to_owned(),
            Printer::new(false, false),
            ClientOptions::default(),
        );
        let machine = Self {
            dir,
            ctx,
            proofs: RefCell::default(),
        };
        machine.says(FILE);
        machine
    }

    fn says(&self, file: &str) {
        fs::write(self.dir.path().join(".git/yw/run.toml"), file).unwrap();
    }

    /// What a run by the usual agents, `reviewed` or not, can be handed to here.
    fn takeovers(&self, reviewed: bool) -> Takeovers<'_> {
        let name = hosts::AGENT_PROGRAMS[0].1.name().to_owned();
        let policy = Policy {
            settings: RunFile::parse(FILE).unwrap().settings,
            base_chosen: false,
            implementer: name.clone(),
            reviewer: name,
            isolations: BTreeMap::new(),
            extensions: Vec::new(),
        };
        Takeovers {
            ctx: &self.ctx,
            checkout: self.dir.path().to_owned(),
            policy: Some(policy),
            reviewed,
            proofs: &self.proofs,
        }
    }
}

fn agents(profile: Option<&str>) -> ChosenAgents {
    ChosenAgents {
        profile: profile.map(|name| name.parse().unwrap()),
    }
}

fn at_work() -> Run {
    record(vec![], true).progress.run
}

/// The sessions of a run that had `count` of them.
fn sessions(count: u32) -> RunSessions {
    let agent = RunAgent {
        program: AgentProgramName::parse(hosts::AGENT_PROGRAMS[0].1.name()).unwrap(),
        model: None,
        effort: None,
    };
    let at = OffsetDateTime::UNIX_EPOCH;
    let begun = RunSessions::begun(None, agent.clone(), at);
    (1..count).fold(begun, |mut sessions, _| {
        sessions.begin_next(None, agent.clone(), at).unwrap();
        sessions
    })
}

#[test]
fn words_are_put_off_with_the_reason_that_this_machine_cannot_do_what_is_asked_for_with_them() {
    let machine = Machine::new();
    let why = |new_session, chosen: Option<ChosenAgents>, had| {
        let said = SaidToRun {
            key: SendingKey::parse("w-1").unwrap(),
            text: RunWords::parse("Go on.").unwrap(),
            pictures: WordPictures::default(),
            wish: WordsWish::new(new_session, chosen).ok(),
        };
        let judged = machine
            .takeovers(true)
            .judge(&said, &at_work(), Some(&sessions(had)));
        judged.err().map(|refused| refused.why)
    };
    let of = |name: &str| Some(agents(Some(name)));
    let (none, unready) = (Some(WhyPutOff::NoAgents), Some(WhyPutOff::NotReady));
    let full = Some(WhyPutOff::TooManySessions);
    for (new_session, chosen, had, reason) in [
        (false, None, 100, None),
        (false, of("fast"), 1, None),
        (false, of("gone"), 1, none),
        (false, of("strange"), 1, unready),
        (false, of("odd"), 1, unready),
        (true, of("fast"), 99, None),
        (true, of("fast"), 100, full),
        (true, None, 100, full),
        (false, of("fast"), 100, None),
    ] {
        let told = why(new_session, chosen.clone(), had);
        assert_eq!(told, reason, "{new_session} {chosen:?} {had}");
    }
    machine.says("[run");
    assert_eq!(why(false, Some(agents(None)), 1), unready);
}

#[test]
fn what_stands_in_the_way_of_a_return_is_named_on_this_machine_and_nowhere_else() {
    let mine = vec!["config/local.toml".to_owned()];
    let lock = "/home/alice/config/local.toml/index.lock".into();
    let run = at_work();
    for (obstacle, why) in [
        (Obstacle::NotInGit(mine.clone()), FileInTheWay),
        (Obstacle::Copied(mine.clone()), FileInTheWay),
        (Obstacle::Submodules(mine), SubmoduleMoved),
        (Obstacle::Locked(lock), TreeLocked),
    ] {
        let error = NoWayBack::InTheWay(vec![obstacle]);
        let left = Refused::no_way_back(why, &error).leaves(&SendingKey::parse("w-1").unwrap());
        assert!(left.why().contains("config/local.toml"), "{}", left.why());
        let failure = left.into_failure(run.key());
        assert!(failure.message.contains("config/local.toml"));
        let told = failure.told.unwrap();
        assert!(!told.contains("local.toml"), "{told}");
        // Without the files nothing goes back either while the lock is there.
        let is_of_the_files = why != TreeLocked;
        let stands = told.contains("something stands in the way");
        assert_eq!(stands, is_of_the_files, "{told}");
        for said in [&failure.message, &told] {
            let without_them = said.contains("--instead --back-to <turn>");
            assert_eq!(without_them, is_of_the_files, "{said}");
        }
    }
}

#[test]
fn words_for_a_reviewer_are_neither_taken_nor_put_off_by_the_agent_at_work() {
    let machine = Machine::new();
    let gone = SaidToRun::from(request(Some(agents(Some("gone")))));
    let taken = machine
        .takeovers(true)
        .takes(&gone, &at_work(), Some(&sessions(1)));
    assert_eq!(taken.map_err(|left| left.put_off), Ok(false));
}

/// A run that ended a turn in each of these sessions, and the sessions with who led them. It goes on with
/// the usual agent.
fn led_by(led: &[(Option<&str>, &str, Option<&str>)]) -> (Run, RunSessions) {
    let numbers = 1..=u32::try_from(led.len()).unwrap();
    let list = numbers
        .clone()
        .zip(led)
        .map(|(number, (profile, program, model))| {
            json!({
                "number": number, "agents": profile, "program": program, "model": model,
                "began_at": "2026-01-02T03:04:05Z",
            })
        });
    let sessions = json!({"current": led.len(), "list": list.collect::<Vec<_>>()});
    let turns: Vec<_> = numbers.map(|number| (number, "Done.")).collect();
    let ended = after_turns(record(vec![], true), &turns);
    (
        ended.progress.run,
        serde_json::from_value(sessions).unwrap(),
    )
}

fn back_to(turn: u32) -> SaidToRun {
    let to = GoBackTo::After(TurnNumber::new(turn).unwrap());
    said("w-1", "Try it by hand.", Some(GoBack { to, files: false }))
}

#[test]
fn words_that_ask_to_go_back_wait_with_the_reason_that_nobody_here_can_go_on_from_there() {
    let machine = Machine::new();
    let own = hosts::AGENT_PROGRAMS[0].1.name();
    let (run, sessions) = led_by(&[
        (None, own, None),
        (Some("fast"), own, Some("example-fast")),
        (Some("gone"), own, None),
        (Some("strange"), "Nobody", None),
        (None, own, None),
    ]);
    let why = |run: &Run, sessions: &RunSessions, turn| {
        let taken = machine
            .takeovers(true)
            .takes(&back_to(turn), run, Some(sessions));
        taken.map_err(|left| left.put_off.why)
    };
    for (turn, expected) in [
        (1, Ok(true)),
        (2, Ok(true)),
        (3, Err(WhyPutOff::NoAgents)),
        (4, Err(WhyPutOff::NotReady)),
    ] {
        assert_eq!(why(&run, &sessions, turn), expected, "{turn}");
    }
    // What came after the first turn is in its session, so it goes on in a new one.
    let two = after_turns(record(vec![], true), &[(1, "Done."), (1, "Done.")]);
    let full = self::sessions(100);
    let new = why(&two.progress.run, &full, 1);
    assert_eq!(new, Err(WhyPutOff::TooManySessions));
    assert_eq!(why(&two.progress.run, &full, 2), Ok(true));
}

#[test]
fn the_agent_of_an_earlier_session_goes_on_with_the_options_it_had_whatever_its_profile_says_now() {
    let machine = Machine::new();
    let own = hosts::AGENT_PROGRAMS[0].1.name();
    let (_, sessions) = led_by(&[(Some("fast"), own, Some("example-before"))]);
    let next = machine.takeovers(true).next(Heir::Of(&sessions.all()[0]));
    let next = next.map_err(|refused| refused.failure).unwrap();
    assert_eq!(next.programs.implementer.name(), own);
    let settings = next.settings;
    let model = settings.implementer_profile.model.as_deref();
    assert_eq!(model, Some("example-before"));
    let profile = settings.profile_of(RunRole::Implementer);
    assert_eq!(profile.map(ProfileName::as_str), Some("fast"));
}

/// Every reviewer has a model of its own, and that of `fast` a variable. Only the implementer of `alone`
/// cannot work, and only the reviewers of the last two.
fn reviewers() -> String {
    let own = hosts::AGENT_PROGRAMS[0].0;
    format!(
        "[run]\n[run.reviewer_profile]\nmodel = 'example-usual'\n\
         [run.profiles.fast.reviewer_profile]\nmodel = 'example-fast'\n\
         environment = {{ LOG_LEVEL = 'debug' }}\n\
         [run.profiles.alone]\nimplementer = 'nobody'\nreviewer = '{own}'\n\
         reviewer_profile = {{ model = 'example-alone' }}\n\
         [run.profiles.strange]\nreviewer = 'nobody'\n\
         [run.profiles.odd.reviewer_profile]\nreasoning_effort = 'nonesuch'\n\
         [[run.checks]]\nname = 'tests'\ncommand = 'true'\n"
    )
}

#[test]
fn a_review_on_request_is_by_the_reviewer_who_was_chosen_or_the_runs_own_or_else_the_usual_one() {
    let machine = Machine::new();
    machine.says(&reviewers());
    let of = |name: &str| Some(agents(Some(name)));
    for (reviewed, chosen, model, level) in [
        (true, of("fast"), "example-fast", Some("debug")),
        (true, of("alone"), "example-alone", None),
        (true, Some(agents(None)), "example-usual", None),
        (true, None, "example-pinned", None),
        (false, None, "example-usual", None),
    ] {
        let mut takeovers = machine.takeovers(reviewed);
        let pinned = &mut takeovers.policy.as_mut().unwrap().settings;
        pinned.reviewer_profile.model = Some("example-pinned".to_owned());
        let looks = takeovers.looker(&request(chosen.clone()));
        let looks = looks.map_err(|refused| refused.failure).unwrap();
        assert_eq!(looks.profile.model.as_deref(), Some(model), "{chosen:?}");
        let given = looks.environment.value(&"LOG_LEVEL".parse().unwrap());
        assert_eq!(given.map(VariableValue::as_str), level, "{chosen:?}");
    }
}

#[test]
fn a_review_is_put_off_with_the_reason_that_nobody_here_can_do_it() {
    let machine = Machine::new();
    machine.says(&reviewers());
    let why = |name: &str| {
        let takeovers = machine.takeovers(true);
        let looks = takeovers.looker(&request(Some(agents(Some(name)))));
        looks.err().map(|refused| refused.why)
    };
    assert_eq!(why("gone"), Some(WhyPutOff::NoAgents));
    for unready in ["strange", "odd"] {
        assert_eq!(why(unready), Some(WhyPutOff::NotReady), "{unready}");
    }
    machine.says("[run");
    assert_eq!(why("fast"), Some(WhyPutOff::NotReady));
}

#[test]
fn a_reviewer_that_was_found_and_not_named_is_named_once_another_agent_does_the_work() {
    let machine = Machine::new();
    let own = hosts::AGENT_PROGRAMS[0].0;
    for (reviewed, chosen, reviewer) in [
        (true, Some("fast"), Some(own)),
        (true, None, None),
        (false, Some("fast"), None),
    ] {
        let next = machine
            .takeovers(reviewed)
            .next(Heir::Chosen(&agents(chosen)));
        let next = next.map_err(|refused| refused.failure).unwrap();
        let named = next.settings.reviewer.as_deref();
        assert_eq!(named, reviewer, "{reviewed} {chosen:?}");
    }
}

/// The work brings together what went apart. Whatever else is in the way of the words is there after it.
#[test]
fn work_on_something_else_lifts_only_that_the_branches_went_apart() {
    for (why, outlasts) in [
        (NoAgents, true),
        (NotReady, true),
        (TooManySessions, true),
        (BranchesApart, false),
        (FileInTheWay, true),
        (SubmoduleMoved, true),
        (TreeLocked, true),
        (CommitGone, true),
        (OthersCameIn, true),
        (WhyPutOff::Other, true),
    ] {
        assert_eq!(outlasts_work(why), outlasts, "{why:?}");
    }
}
