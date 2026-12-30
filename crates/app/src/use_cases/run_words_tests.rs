//! What members ask of their runs together with their words: kept with them, judged by what the run's
//! machine told, and given with the words the run saw.

use yw_domain::item::SendingKey;
use yw_domain::run::agents::{AgentProgramName, ProfileName, RunAgent};
use yw_domain::run::sessions::{RunSession, RunSessions, SessionNumber};
use yw_domain::run::wishes::{ChosenAgents, TakesWithWords, WishKind, WordsWish};
use yw_domain::run::words::{RunWords, SaidToRun};
use yw_domain::run::{RunItem, RunItems, RunKey, RunReport, RunStanding, RunState};

use super::testing::{Env, START};
use super::*;
use crate::error::{AppError, RunWordsRefused};

/// A run of Bob's that an agent works on.
struct Scene {
    env: Env,
    app: UseCases,
}

const ALL: [WishKind; 2] = [WishKind::NewSession, WishKind::Agents];

fn run() -> RunKey {
    RunKey::parse("r-0123456789ab").unwrap()
}

fn key(text: &str) -> SendingKey {
    SendingKey::parse(text).unwrap()
}

/// As many sessions, on a machine that can do these wishes.
fn sessions(count: u32, takes: &[WishKind]) -> RunSessions {
    let session = |number| RunSession {
        number: SessionNumber::new(number).unwrap(),
        agents: None,
        agent: RunAgent {
            program: AgentProgramName::parse("some-agent").unwrap(),
            model: None,
            effort: None,
        },
        began_at: START,
        context: None,
        shortened: 0,
    };
    let list = (1..=count).map(session).collect();
    let sessions = RunSessions::new(SessionNumber::FIRST, list).unwrap();
    sessions.taking(takes.iter().copied().collect())
}

/// The wish for a new session.
fn anew() -> WordsWish {
    WordsWish::new(true, None).unwrap()
}

/// The wish for the agents of the profile `fast`.
fn fast() -> WordsWish {
    let profile = ProfileName::parse("fast").ok();
    WordsWish::new(false, Some(ChosenAgents { profile })).unwrap()
}

/// Whoever comes for words and takes everything that goes with them.
fn everything() -> TakesWithWords {
    TakesWithWords {
        pictures: true,
        wishes: ALL.into_iter().collect(),
    }
}

fn saying(sending: &str, instead_of: Option<&str>, wish: Option<Option<WordsWish>>) -> Saying {
    Saying {
        key: key(sending),
        text: RunWords::parse("Keep the old button.").unwrap(),
        pictures: None,
        instead_of: instead_of.map(key),
        wish,
    }
}

impl Scene {
    async fn new() -> Self {
        let env = Env::new().await;
        let app = UseCases::new(&env.deps);
        let scene = Self { env, app };
        scene.tells(1, sessions(1, &ALL)).await;
        scene
    }

    /// The run's machine reports these sessions.
    async fn tells(&self, seq: u64, sessions: RunSessions) {
        let of_item = RunItem {
            item: self.env.item("gh:acme/widgets#7").await,
            claimed_at: None,
        };
        let report = RunReport {
            seq,
            standing: RunStanding {
                state: RunState::Implementing,
                held_up: false,
                round: 1,
                checks: None,
            },
            reason: None,
            items: RunItems::new(vec![of_item]).unwrap(),
            machine: None,
            spending: None,
            story: None,
            pipeline: None,
            sessions: Some(sessions),
            began: None,
            drift: None,
        };
        let reports = &self.app.reported_runs;
        let bob = &self.env.bob.actor;
        reports.report(bob, run(), report).await.unwrap();
    }

    async fn says(&self, saying: Saying) -> Result<(), AppError> {
        let bob = &self.env.bob.actor;
        self.app.run_words.say(bob, run(), saying).await
    }

    /// What waits, read by somebody who leaves it.
    async fn waits(&self) -> SaidToRun {
        let (bob, every) = (&self.env.bob.actor, everything());
        let waits = self.app.run_words.waiting(bob, run(), &every);
        waits.await.unwrap().unwrap()
    }

    /// What the process at the run's work is given, which saw the words under `seen`.
    async fn takes(&self, seen: Option<&str>) -> Option<SaidToRun> {
        let (bob, every, seen) = (&self.env.bob.actor, everything(), seen.map(key));
        let words = &self.app.run_words;
        let given = words.hand_over(bob, run(), &every, seen.as_ref());
        given.await.unwrap()
    }
}

#[tokio::test]
async fn a_wish_goes_over_to_the_words_said_in_place_of_others_until_it_is_changed_or_taken_away() {
    let scene = Scene::new().await;
    for (sending, instead_of, wish, expected) in [
        ("w-1", None, Some(Some(anew())), Some(anew())),
        ("w-2", Some("w-1"), None, Some(anew())),
        ("w-3", Some("w-2"), Some(Some(fast())), Some(fast())),
        ("w-4", Some("w-3"), Some(None), None),
        ("w-5", Some("w-4"), Some(Some(anew())), Some(anew())),
    ] {
        scene.says(saying(sending, instead_of, wish)).await.unwrap();
        assert_eq!(scene.waits().await.wish, expected, "{sending}");
    }

    let (bob, last) = (&scene.env.bob.actor, key("w-5"));
    let heard = scene.app.run_words.heard(bob, run(), &last);
    heard.await.unwrap();
    scene.says(saying("w-6", None, None)).await.unwrap();
    assert_eq!(scene.waits().await.wish, None, "that was asked for once");
}

#[tokio::test]
async fn the_wish_that_words_would_wait_with_is_one_the_run_can_do_as_its_machine_told_last() {
    let scene = Scene::new().await;
    let first = || saying("w-1", None, Some(Some(anew())));
    scene.says(first()).await.unwrap();

    scene.tells(2, sessions(1, &[])).await;
    let stays = scene.says(saying("w-2", Some("w-1"), None)).await;
    let refused = stays.unwrap_err();
    assert!(
        matches!(
            refused,
            AppError::RunWords(RunWordsRefused::NotUnderstood { .. })
        ),
        "{refused:?}"
    );
    assert_eq!(scene.waits().await.key, key("w-1"));
    scene.says(first()).await.unwrap();

    scene.tells(3, sessions(SessionNumber::MAX, &ALL)).await;
    let another = saying("w-2", Some("w-1"), Some(Some(anew())));
    let refused = scene.says(another).await.unwrap_err();
    assert!(
        matches!(
            refused,
            AppError::RunWords(RunWordsRefused::TooManySessions { .. })
        ),
        "{refused:?}"
    );

    scene.tells(4, sessions(1, &[])).await;
    let without = saying("w-2", Some("w-1"), Some(None));
    scene.says(without).await.unwrap();
}

#[tokio::test]
async fn a_run_is_given_the_words_it_saw_and_others_that_wait_by_then_stay_their_members() {
    let scene = Scene::new().await;
    scene.says(saying("w-1", None, None)).await.unwrap();
    scene.says(saying("w-2", Some("w-1"), None)).await.unwrap();
    assert_eq!(scene.takes(Some("w-1")).await, None);
    scene.says(saying("w-3", Some("w-2"), None)).await.unwrap();

    let given = scene.takes(Some("w-3")).await.unwrap();
    assert_eq!(given.key, key("w-3"));
    let late = scene.says(saying("w-4", Some("w-3"), None)).await;
    let refused = late.unwrap_err();
    assert!(
        matches!(refused, AppError::RunWords(RunWordsRefused::Taken { .. })),
        "{refused:?}"
    );
}
