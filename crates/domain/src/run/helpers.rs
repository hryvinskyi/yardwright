//! The helpers of a run, as its steps tell of them.

use super::step::{HelperEnd, RunStepBody, StepId, StepLine};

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
    },
    /// It ended.
    Ended(HelperEnd),
}

impl HelperWord {
    /// What a step with this body says of a helper; `None` when it tells of something else.
    pub fn of(body: &RunStepBody) -> Option<Self> {
        let (helper, news) = match body {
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
                (HelperNews::Started { role, title }, None) => helpers.push(Self {
                    helper,
                    role,
                    title,
                    end: None,
                }),
                (HelperNews::Started { .. }, Some(known)) => known.end = None,
                (HelperNews::Ended(end), Some(known)) => known.end = Some(end),
                (HelperNews::Ended(_), None) => {}
            }
        }
        helpers
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::step::StepText;

    fn told(steps: Vec<RunStepBody>) -> Vec<(String, Option<HelperEnd>)> {
        let helpers = RunHelper::told_by(steps.iter().filter_map(HelperWord::of).collect());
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
    fn the_end_of_a_helper_nobody_started_tells_of_none() {
        assert!(told(vec![ended("h-1", HelperEnd::Done)]).is_empty());
    }
}
