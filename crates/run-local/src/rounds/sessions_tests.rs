//! What becomes of the sessions of a run once its person chose who goes on with its work.

use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::item::SendingKey;
use yw_domain::radar::BranchName;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::wishes::{ChosenAgents, WordsWish};
use yw_domain::run::words::{RunWords, SaidToRun, WordPictures};
use yw_run::{AgentKind, AgentSession, RunKey, Spent, Step};

use super::*;
use crate::settings::{RunFile, RunSettings};

struct Named(&'static str);

impl AgentKind for Named {
    fn name(&self) -> &'static str {
        self.0
    }

    fn command(&self) -> &'static str {
        self.0
    }
}

/// The agent that does the work by `settings`.
fn worker(settings: &RunSettings) -> Worker<'_> {
    let program: &dyn AgentKind = match settings.implementer.as_deref() {
        Some("beta") => &Named("two"),
        _ => &Named("one"),
    };
    Worker { program, settings }
}

/// The file has a profile of the usual program with another model, one of another program, and one that
/// names a reviewer alone.
fn file() -> RunFile {
    let text = "[run]\nimplementer = 'alpha'\nreviewer = 'beta'\n\
                [run.implementer_profile]\nmodel = 'one-small'\n\
                [run.profiles.fast.implementer_profile]\nmodel = 'one-large'\n\
                [run.profiles.careful]\nimplementer = 'beta'\n\
                [run.profiles.strict.reviewer_profile]\nmodel = 'two-large'\n\
                [[run.checks]]\nname = 'tests'\ncommand = 'true'\n";
    RunFile::parse(text).unwrap()
}

fn profile(name: &str) -> ProfileName {
    ProfileName::parse(name).unwrap()
}

fn agents(name: Option<&str>) -> ChosenAgents {
    let profile = name.map(profile);
    ChosenAgents { profile }
}

/// A run whose agent by `settings` worked in its first session, and which was asked for this since.
fn asked(settings: &RunSettings, new_session: bool, chosen: Option<ChosenAgents>) -> Progress {
    let place = Workplace {
        tree: "tree".into(),
        branch: BranchName::parse("alice/1-work").unwrap(),
        base: CommitSha::parse(&"a".repeat(40)).unwrap(),
        from: None,
    };
    let said = SaidToRun {
        key: SendingKey::parse("w-1").unwrap(),
        text: RunWords::parse("Go on.").unwrap(),
        pictures: WordPictures::default(),
        wish: Some(WordsWish::new(new_session, chosen).unwrap()),
    };
    let new = Run::new(
        RunKey::parse("r-0123456789ab").unwrap(),
        ItemId(1),
        settings.limits,
    );
    let run = [Step::Prepared(place), Step::Told(said)]
        .into_iter()
        .fold(new, |run, step| run.after(step, Spent::default()).unwrap());
    let begins = serde_json::json!({"run": run, "session": null, "summary": ""});
    let mut progress: Progress = serde_json::from_value(begins).unwrap();
    progress.session = Some(AgentSession {
        id: "s-1".to_owned(),
        cost: None,
    });
    let agent = settings
        .implementer_profile
        .agent_in(worker(settings).program)
        .unwrap();
    let began_at = OffsetDateTime::UNIX_EPOCH;
    progress.sessions = Some(RunSessions::begun(
        settings.profile.clone(),
        agent,
        began_at,
    ));
    progress
}

/// Who leads the last session of the run, by its profile, its program and its model; and the number of
/// that session.
fn last_led(progress: &Progress) -> (u32, Option<&str>, &str, Option<&str>) {
    let sessions = progress.sessions.as_ref().unwrap();
    let last = sessions.all().last().unwrap();
    assert_eq!(sessions.current(), last.number);
    (
        last.number.get(),
        last.agents.as_ref().map(ProfileName::as_str),
        last.agent.program.as_str(),
        last.agent.model.as_ref().map(|model| model.as_str()),
    )
}

#[test]
fn another_program_or_a_wish_for_it_begins_a_new_session_and_any_other_agent_goes_on_in_the_same() {
    let file = file();
    let (small, large) = (Some("one-small"), Some("one-large"));
    // The profile the run began with, the one that is chosen, and whether a new session is asked for.
    // Then the last session, and whether the agent goes on with the conversation.
    for (began, chosen, anew, led, goes_on) in [
        (None, None, false, (1, None, "one", small), true),
        (None, None, true, (2, None, "one", small), false),
        (
            None,
            Some("fast"),
            false,
            (1, Some("fast"), "one", large),
            true,
        ),
        (
            None,
            Some("fast"),
            true,
            (2, Some("fast"), "one", large),
            false,
        ),
        (
            None,
            Some("careful"),
            false,
            (2, Some("careful"), "two", None),
            false,
        ),
        // It leaves the work to the usual agent.
        (
            None,
            Some("strict"),
            false,
            (1, Some("strict"), "one", small),
            true,
        ),
        (Some("fast"), None, false, (1, None, "one", small), true),
        (Some("careful"), None, false, (2, None, "one", small), false),
    ] {
        let case = format!("{began:?} {chosen:?} {anew}");
        let before = began.map_or_else(
            || file.settings.clone(),
            |name| file.with(&profile(name)).unwrap(),
        );
        let chosen = agents(chosen);
        let next = file.handed_over(&before, &chosen).unwrap();
        let mut progress = asked(&before, anew, Some(chosen));
        let first = progress.sessions.clone().unwrap().all()[0].clone();
        progress.hand_over(worker(&before), worker(&next)).unwrap();

        assert_eq!(last_led(&progress), led, "{case}");
        assert_eq!(progress.session.is_some(), goes_on, "{case}");
        assert_eq!(progress.run.wish(), None, "{case}");
        let is_untold = progress.run.given().handing_over.is_some();
        assert_eq!(is_untold, !goes_on, "{case}");
        if !goes_on {
            let sessions = progress.sessions.unwrap();
            assert_eq!(sessions.all()[0], first, "{case}: it stays as it was");
        }
    }
}

#[test]
fn agents_chosen_before_anybody_worked_begin_the_first_session() {
    let file = file();
    let chosen = agents(Some("careful"));
    let next = file.handed_over(&file.settings, &chosen).unwrap();
    let mut progress = asked(&file.settings, true, Some(chosen));
    (progress.session, progress.sessions) = (None, None);
    progress
        .hand_over(worker(&file.settings), worker(&next))
        .unwrap();
    assert_eq!(progress.sessions, None, "it is noted once its agent starts");
    assert_eq!(progress.run.wish(), None);
    assert!(progress.run.given().handing_over.is_none());
}

#[test]
fn a_conversation_that_an_older_yw_began_is_the_first_session_of_the_agent_that_led_it() {
    let file = file();
    let chosen = agents(Some("careful"));
    let next = file.handed_over(&file.settings, &chosen).unwrap();
    let mut progress = asked(&file.settings, false, Some(chosen));
    progress.sessions = None;
    progress
        .hand_over(worker(&file.settings), worker(&next))
        .unwrap();
    assert_eq!(last_led(&progress), (2, Some("careful"), "two", None));
    let sessions = progress.sessions.unwrap();
    assert_eq!(sessions.all()[0].agent.program.as_str(), "one");
}

#[test]
fn a_run_that_can_have_no_more_sessions_is_handed_to_no_other_program() {
    let file = file();
    let chosen = agents(Some("careful"));
    let next = file.handed_over(&file.settings, &chosen).unwrap();
    let mut progress = asked(&file.settings, false, Some(chosen));
    let sessions = progress.sessions.as_mut().unwrap();
    while !sessions.are_full() {
        let agent = sessions.all()[0].agent.clone();
        sessions
            .begin_next(None, agent, OffsetDateTime::UNIX_EPOCH)
            .unwrap();
    }
    let before = progress.clone();
    let handed_over = progress.hand_over(worker(&file.settings), worker(&next));
    assert!(handed_over.is_err());
    assert_eq!(progress, before);
}
