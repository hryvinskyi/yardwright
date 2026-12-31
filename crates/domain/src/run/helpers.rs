//! The helpers of a run, as its steps tell of them.

use super::sessions::{RunSessions, SessionNumber};
use super::step::{HelperEnd, RunStep, RunStepBody, StepId, StepLine};

/// What a step of a run says of a helper, without the texts it holds beside that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperWord {
    /// The helper, as its own steps name it.
    pub helper: StepId,
    /// What became of it.
    pub news: HelperNews,
}

/// What became of a helper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelperNews {
    /// It was started.
    Started {
        /// What kind of helper it is.
        role: StepLine,
        /// Its task in short.
        title: StepLine,
        /// The session of the run it was started in.
        session: SessionNumber,
    },
    /// It ended.
    Ended(HelperEnd),
}

impl HelperWord {
    /// What a step says of a helper; `None` when it tells of something else.
    pub fn of(step: &RunStep) -> Option<Self> {
        let (helper, news) = match &step.body {
            RunStepBody::HelperStarted {
                helper,
                role,
                title,
                ..
            } => (
                helper,
                HelperNews::Started {
                    role: role.clone(),
                    title: title.clone(),
                    session: step.in_session(),
                },
            ),
            RunStepBody::HelperEnded { helper, state, .. } => (helper, HelperNews::Ended(*state)),
            RunStepBody::Entered { .. }
            | RunStepBody::Said { .. }
            | RunStepBody::Thought { .. }
            | RunStepBody::Planned { .. }
            | RunStepBody::Called { .. }
            | RunStepBody::Answered { .. }
            | RunStepBody::Edited { .. }
            | RunStepBody::Checked { .. }
            | RunStepBody::Asked { .. }
            | RunStepBody::Told { .. }
            | RunStepBody::NotReviewed { .. }
            | RunStepBody::WentBack { .. }
            | RunStepBody::CutOff
            | RunStepBody::Lost => return None,
        };
        Some(Self {
            helper: helper.clone(),
            news,
        })
    }
}

/// A helper an agent of a run started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunHelper {
    /// The helper, as its own steps name it.
    pub helper: StepId,
    /// What kind of helper it is.
    pub role: StepLine,
    /// Its task in short.
    pub title: StepLine,
    /// The session of the run it was started in, the last time it was.
    pub session: SessionNumber,
    /// How it ended; `None` while nothing said so.
    pub end: Option<HelperEnd>,
}

impl RunHelper {
    /// The helpers `words` say were started, the one started first first, each as the last word of
    /// it leaves it. One started again is at work again.
    pub fn told_by(words: Vec<HelperWord>) -> Vec<Self> {
        let mut helpers: Vec<Self> = Vec::new();
        for HelperWord { helper, news } in words {
            let known = helpers.iter_mut().find(|known| known.helper == helper);
            match (news, known) {
                (
                    HelperNews::Started {
                        role,
                        title,
                        session,
                    },
                    None,
                ) => helpers.push(Self {
                    helper,
                    role,
                    title,
                    session,
                    end: None,
                }),
                (HelperNews::Started { session, .. }, Some(known)) => {
                    known.session = session;
                    known.end = None;
                }
                (HelperNews::Ended(end), Some(known)) => known.end = Some(end),
                (HelperNews::Ended(_), None) => {}
            }
        }
        helpers
    }

    /// Whether its agent went on in another session of these before anything told how it ended, so that
    /// nothing will.
    pub fn is_left(&self, sessions: Option<&RunSessions>) -> bool {
        self.end.is_none() && sessions.is_some_and(|told| told.current() != self.session)
    }
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;

    use super::*;
    use crate::run::agents::{AgentProgramName, RunAgent};
    use crate::run::step::StepText;

    /// The helpers that these steps tell of, each step with the session it names.
    fn helpers(steps: Vec<(Option<u32>, RunStepBody)>) -> Vec<RunHelper> {
        let steps = steps.into_iter().map(|(session, body)| RunStep {
            seq: 1,
            at: OffsetDateTime::UNIX_EPOCH,
            agent: None,
            session: session.map(|number| SessionNumber::new(number).unwrap()),
            turn: None,
            body,
        });
        RunHelper::told_by(steps.filter_map(|step| HelperWord::of(&step)).collect())
    }

    fn told(steps: Vec<RunStepBody>) -> Vec<(String, Option<HelperEnd>)> {
        let helpers = helpers(steps.into_iter().map(|body| (None, body)).collect());
        let short = helpers.iter().map(|one| (one.helper.to_string(), one.end));
        short.collect()
    }

    fn started(helper: &str) -> RunStepBody {
        RunStepBody::HelperStarted {
            helper: StepId::parse(helper).unwrap(),
            call: None,
            role: StepLine::parse("Explore").unwrap(),
            title: StepLine::parse("Find the rounding").unwrap(),
            task: StepText::of("Find it"),
        }
    }

    fn ended(helper: &str, state: HelperEnd) -> RunStepBody {
        RunStepBody::HelperEnded {
            helper: StepId::parse(helper).unwrap(),
            state,
            summary: None,
        }
    }

    #[test]
    fn a_helper_stands_as_the_last_word_of_it_says() {
        let first = [
            started("h-2"),
            started("h-1"),
            ended("h-2", HelperEnd::Failed),
        ];
        let named = |end| vec![("h-2".to_owned(), end), ("h-1".to_owned(), None)];
        assert_eq!(told(first.to_vec()), named(Some(HelperEnd::Failed)));

        let again = [first.to_vec(), vec![started("h-2")]].concat();
        assert_eq!(told(again), named(None));
    }

    #[test]
    fn a_helper_is_left_once_its_agent_goes_on_in_a_session_it_was_not_started_in() {
        let agent = RunAgent {
            program: AgentProgramName::parse("Agent One").unwrap(),
            model: None,
            effort: None,
        };
        let mut sessions = RunSessions::begun(None, agent.clone(), OffsetDateTime::UNIX_EPOCH);
        let steps = vec![
            (None, started("h-1")),
            (None, started("h-2")),
            (None, started("h-3")),
            (Some(2), started("h-2")),
            (Some(2), ended("h-3", HelperEnd::Stopped)),
        ];
        let left = |sessions: Option<&RunSessions>| -> Vec<bool> {
            let helpers = helpers(steps.clone());
            helpers.iter().map(|one| one.is_left(sessions)).collect()
        };
        assert_eq!(
            left(None),
            [false; 3],
            "a machine that tells of no sessions"
        );
        sessions
            .begin_next(None, agent, OffsetDateTime::UNIX_EPOCH)
            .unwrap();
        assert_eq!(left(Some(&sessions)), [true, false, false]);
    }

    #[test]
    fn the_end_of_a_helper_nobody_started_tells_of_none() {
        assert!(told(vec![ended("h-1", HelperEnd::Done)]).is_empty());
    }
}
