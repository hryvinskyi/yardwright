//! The answers a run gives a person to read, and what the person says of them.

use serde::{Deserialize, Serialize};

use yw_domain::run::pipeline::{PipelineName, StepOutcome};
use yw_domain::run::questions::Questions;
use yw_domain::run::words::SaidToRun;

use super::{Run, Step};
use crate::pipeline::{Does, PipelineStep};
use crate::state::{Assignment, State};

/// What a step of a run said to its person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepAnswer {
    /// The step.
    pub step: PipelineName,
    /// Which of the answers of the run that a person was given to read it is, counted from 1.
    pub number: u32,
    /// What it says.
    pub text: String,
    /// What it came to, where the step has outcomes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<StepOutcome>,
    /// What the person said of it; none before they did, and where nobody is asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<Verdict>,
}

/// What a step of a run said that no person was given to read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadAnswer {
    /// The step.
    pub step: PipelineName,
    /// What it says.
    pub text: String,
    /// What it came to, where the step has outcomes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<StepOutcome>,
}

/// What the person who runs the work decided in a step that asked them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decided {
    /// The step.
    pub step: PipelineName,
    /// What it asked.
    pub question: String,
    /// What they chose.
    pub outcome: StepOutcome,
}

/// An answer of a step, whether or not a person was given it to read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Answered {
    Read(StepAnswer),
    Unread(UnreadAnswer),
}

/// The latest answers of the steps of a run.
#[derive(Debug, Clone, Default)]
pub(super) struct Answers {
    pub read: Vec<StepAnswer>,
    pub unread: Vec<UnreadAnswer>,
}

/// What a person says of an answer they were asked to approve.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The run goes on from it.
    Approved,
    /// These words say what to change in it.
    ToChange(String),
}

impl Answers {
    /// Keeps `answer` as the latest of its step. No step before that one answers again, so the last that is
    /// kept is the one a person reads.
    pub(super) fn keep(&mut self, answer: Answered) {
        match answer {
            Answered::Read(answer) => {
                self.unread.retain(|before| before.step != answer.step);
                self.read.retain(|before| before.step != answer.step);
                self.read.push(answer);
            }
            Answered::Unread(answer) => {
                self.unread.retain(|before| before.step != answer.step);
                self.unread.push(answer);
            }
        }
    }
}

impl Run {
    /// The latest answer of each step whose answer a person reads, in the order of the steps. What a
    /// step said that more work of the agent follows at once is not among them.
    pub fn step_answers(&self) -> &[StepAnswer] {
        &self.step_answers
    }

    /// Whether what it waits for is the approval of the answer it gave last, and not an answer to a
    /// question of its agent.
    pub fn waits_for_approval(&self) -> bool {
        matches!(self.state, State::WaitingForAnswer(_))
            && self
                .step_now()
                .is_some_and(|step| step.does == Does::Approval)
    }

    /// What its person can choose from where it waits for their decision; empty where it waits for none.
    pub fn outcomes_to_decide(&self) -> &[StepOutcome] {
        let waits = matches!(self.state, State::WaitingForAnswer(_));
        let step = self.step_now().filter(|_| waits);
        let step = step.filter(|step| matches!(step.does, Does::Decision { .. }));
        step.map_or(&[], PipelineStep::outcomes)
    }

    /// Whether what it waits for is said by a person who read the answer it gave last: their approval of it
    /// or their decision.
    pub fn asks_about_its_answer(&self) -> bool {
        self.waits_for_approval() || !self.outcomes_to_decide().is_empty()
    }

    /// Whether the agent answers in words and changes no file, as it does in a step that answers. Conflicts
    /// are settled in the files, whichever step the run stands on.
    pub fn answers_in_words(&self) -> bool {
        self.state != State::Implementing(Assignment::Conflicts) && self.stands_on_an_answer()
    }

    /// Whether the step the run stands on is one that answers.
    pub(super) fn stands_on_an_answer(&self) -> bool {
        self.step_now()
            .is_some_and(|step| matches!(step.does, Does::Answer { .. }))
    }

    /// Whether `text`, which came to `outcome`, answers the step the run stands on: it says something, and
    /// came to one of the outcomes that the step has.
    pub(super) fn is_answered_by(&self, text: &str, outcome: Option<&StepOutcome>) -> bool {
        let outcomes = self.step_now().map_or(&[][..], PipelineStep::outcomes);
        !text.trim().is_empty()
            && (outcomes.is_empty() || outcome.is_some_and(|outcome| outcomes.contains(outcome)))
    }

    /// Whether `step` is an answer that the step the run stands on cannot take for one.
    pub fn is_left_unanswered_by(&self, step: &Step) -> bool {
        matches!(
            step,
            Step::Explained { text, outcome, .. } if !self.is_answered_by(text, outcome.as_ref())
        )
    }

    /// Where the run stands once its agent answered with `text`, which came to `outcome`, its person having
    /// `said` something meanwhile.
    pub(super) fn explained(
        &mut self,
        text: String,
        outcome: Option<StepOutcome>,
        said: Option<SaidToRun>,
    ) -> State {
        if !self.is_answered_by(&text, outcome.as_ref()) {
            self.hear(said);
            return self.cut_off();
        }
        // An outcome that the step does not have decides nothing.
        let has_outcomes = self
            .step_now()
            .is_some_and(|step| !step.outcomes().is_empty());
        let outcome = outcome.filter(|_| has_outcomes);
        self.cuts = 0;
        self.by_word = false;
        self.record_what_was_heard();
        if !self.is_read_after(outcome.as_ref()) {
            self.hear(said);
            self.keep_unread(text, outcome);
            return self.pass_on();
        }
        // A person reads the answer to what they said, unless no agent can start on that any more.
        if said.is_some() && self.limit_before_agent().is_none() {
            self.work_on(said);
            self.keep_unread(text, outcome);
            return State::Implementing(Assignment::Words);
        }
        self.hear(said);
        self.keep_answer(text, outcome);
        self.pass_on()
    }

    /// Where the run stands once its person said `words` of the answer they were to approve, or to decide
    /// upon, with `asked`. Consent and a decision are a choice alone; anything else goes to the agent, so
    /// that no word of it is lost.
    pub(super) fn judged(&mut self, asked: &Questions, words: String) -> State {
        let Some(taken) = asked.taken_alone(&words) else {
            self.say_of_the_answer(Verdict::ToChange(words));
            self.back_to_the_nearest_agent();
            return State::Implementing(Assignment::Changes);
        };
        match self.decided_by(taken) {
            Some(decided) => self.decisions.push(decided),
            None => self.say_of_the_answer(Verdict::Approved),
        }
        self.pass_on()
    }

    fn say_of_the_answer(&mut self, verdict: Verdict) {
        if let Some(answer) = self.step_answers.last_mut() {
            answer.verdict = Some(verdict);
        }
    }

    /// The decision that the choice `taken` is in the step the run stands on; none where that asks for none.
    fn decided_by(&self, taken: &str) -> Option<Decided> {
        let step = self.step_now()?;
        let Does::Decision { question, outcomes } = &step.does else {
            return None;
        };
        let outcome = outcomes.iter().find(|outcome| outcome.as_str() == taken)?;
        Some(Decided {
            step: step.name.clone(),
            question: question.clone(),
            outcome: outcome.clone(),
        })
    }

    /// Whether a person reads what the step the run stands on answers when that comes to `outcome`: they
    /// approve it or decide upon it, or the run ends with it.
    fn is_read_after(&self, outcome: Option<&StepOutcome>) -> bool {
        let mut outcomes = self.came_to();
        if let (Some(step), Some(outcome)) = (self.step_now(), outcome) {
            outcomes.insert(&step.name, outcome);
        }
        let pipeline = self.pipeline();
        let next = pipeline.way(&outcomes).after(self.place());
        let next = pipeline.steps().get(next);
        next.is_none_or(|next| matches!(next.does, Does::Approval | Does::Decision { .. }))
    }

    /// Keeps `text` as the latest answer of the step the run stands on, under a number that no answer had,
    /// one that the run went back before included: what is told of an answer goes by its number.
    fn keep_answer(&mut self, text: String, outcome: Option<StepOutcome>) {
        let given = self.step_answers.last().map_or(0, |answer| answer.number);
        let number = given.max(self.turns.last_answer()) + 1;
        self.keep(|step| {
            Answered::Read(StepAnswer {
                step,
                number,
                text,
                outcome,
                verdict: None,
            })
        });
    }

    /// Keeps `text` as the latest answer of the step the run stands on that no person is given to read.
    /// The agent goes on from it, and one in a new session knows it from here alone.
    fn keep_unread(&mut self, text: String, outcome: Option<StepOutcome>) {
        self.keep(|step| {
            Answered::Unread(UnreadAnswer {
                step,
                text,
                outcome,
            })
        });
    }

    /// Keeps what the step the run stands on answered.
    fn keep(&mut self, answer: impl FnOnce(PipelineName) -> Answered) {
        let Some(step) = self.step_now().map(|step| step.name.clone()) else {
            return;
        };
        let mut answers = Answers {
            read: std::mem::take(&mut self.step_answers),
            unread: std::mem::take(&mut self.unread_answers),
        };
        answers.keep(answer(step));
        self.step_answers = answers.read;
        self.unread_answers = answers.unread;
    }
}
