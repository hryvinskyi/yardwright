//! Which agents a person can have go on with a run on this machine.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::os::unix::fs::PermissionsExt as _;

use tempfile::TempDir;
use time::OffsetDateTime;

use yw_client::ClientOptions;
use yw_domain::item::SendingKey;
use yw_domain::run::agents::{AgentProgramName, RunAgent};
use yw_domain::run::wishes::WordsWish;
use yw_domain::run::words::{RunWords, WordPictures};
use yw_run_local::RunFile;

use super::*;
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

/// The sessions of a run that had `count` of them.
fn sessions(count: u32) -> RunSessions {
    let agent = RunAgent {
        program: AgentProgramName::parse("Some Agent").unwrap(),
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
        let judged = machine.takeovers(true).judge(&said, Some(&sessions(had)));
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
    let said = SaidToRun {
        key: SendingKey::parse("w-1").unwrap(),
        text: RunWords::parse("Look at the rounding.").unwrap(),
        pictures: WordPictures::default(),
        wish: Some(WordsWish::for_review(of("fast"))),
    };
    let judged = machine.takeovers(true).judge(&said, Some(&sessions(1)));
    let told = judged.err().map(|refused| refused.why);
    assert_eq!(told, Some(WhyPutOff::Other), "nobody goes on with a review");
    machine.says("[run");
    assert_eq!(why(false, Some(agents(None)), 1), unready);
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
        let next = machine.takeovers(reviewed).next(&agents(chosen));
        let next = next.map_err(|refused| refused.failure).unwrap();
        let named = next.settings.reviewer.as_deref();
        assert_eq!(named, reviewer, "{reviewed} {chosen:?}");
    }
}
