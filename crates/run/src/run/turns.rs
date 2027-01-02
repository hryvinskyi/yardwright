//! The turns of a run's agent: what each of them was told and answered, and at which commit it ended.
//! They stand in two lines. The talk of a turn is the turns it went on from, and its work is those whose
//! work is in the files. The lines part when the run goes back to an earlier turn and leaves the files.

use std::collections::BTreeSet;
use std::iter::successors;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::item::SendingKey;
use yw_domain::run::sessions::SessionNumber;
use yw_domain::run::turns::{
    AgentTurn, GoBack, GoBackTo, ReturnNumber, RunReturn, RunTurns, TurnFiles, TurnNumber,
};
use yw_domain::run::words::SaidToRun;

use super::answers::{Answered, Answers, Decided, Verdict};
use super::{Exchange, GoingBack, Run, Step, StepRefused};
use crate::limits::Spent;
use crate::state::State;

/// The most characters that are kept of what an agent answered.
const LONGEST_ACCOUNT: usize = 2000;

/// What the machine knows of the work of an agent that just ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worked {
    /// The session it was in.
    pub session: SessionNumber,
    /// The commit it began at.
    pub from: CommitSha,
    /// The commit that holds all it did.
    pub to: CommitSha,
    /// What it answered, in short.
    pub account: String,
    /// When it ended.
    pub at: OffsetDateTime,
}

/// Whether the files of an earlier place of a run can be had.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesOf {
    /// This commit holds them.
    Can(CommitSha),
    /// Work of others came into the branch since, which would be undone with them.
    OthersCameIn,
}

/// What the files are to an agent that goes on from an earlier turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilesSince {
    /// What they were when that turn ended.
    AsThen,
    /// Something was done to them after it.
    Changed,
}

/// The last turn of each line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Lines {
    pub talk: TurnNumber,
    pub work: TurnNumber,
}

/// One turn. Its number is its place among all of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Turn {
    session: SessionNumber,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
    /// How many steps of the pipeline were behind it.
    place: usize,
    from: CommitSha,
    to: CommitSha,
    /// How many times work of others had come into the branch when it ended.
    others: u32,
    /// The turns it went on from; `None` for the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after: Option<Lines>,
    /// What the person who runs it said, and this turn was told as its work.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    heard: Vec<SaidToRun>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    clarifications: Vec<Exchange>,
    /// What they said of the last answer they had read before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    judged: Option<Verdict>,
    /// Its answer in a step that answers. The first turn also has what the run answered before any turn
    /// was written down.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    answers: Vec<Answered>,
    /// What the person who runs it had decided before it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    decided: Vec<Decided>,
    /// The beginning of what its agent answered.
    account: String,
}

/// One time that the run went back. Its number is its place among all of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Return {
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
    back: GoBack,
    /// The commit the branch stood on before it.
    from: CommitSha,
    /// How many times work of others had come into the branch then.
    others: u32,
    /// Where both lines ended before it.
    before: Lines,
}

/// The turns of a run and its returns to them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Turns {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    all: Vec<Turn>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    returns: Vec<Return>,
    /// Where both lines end; `None` before the first turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    now: Option<Lines>,
    /// The turn whose work its pull request shows, with all that this one went on from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shown: Option<TurnNumber>,
    /// How many of the words of the first turn its pull request had shown before that turn.
    #[serde(default)]
    shown_before: usize,
    /// How many times work of others came into the branch.
    #[serde(default)]
    others: u32,
    /// The return that is asked for, until it is done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    intent: Option<GoingBack>,
    /// The keys of words that no turn heard and the run goes on without, and of all that asked for a
    /// return.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    let_go: Vec<SendingKey>,
    /// What the files are to the turn it went back to, until an agent answered after that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    since: Option<FilesSince>,
    /// The sessions in which an agent began to work after the last of their turns, and did not finish.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    begun_after_their_turns: BTreeSet<SessionNumber>,
}

/// The place in its list of what is numbered `number` from 1.
fn index_of(number: u32) -> Option<usize> {
    usize::try_from(number).ok()?.checked_sub(1)
}

/// The number of what stands at `index` of its list.
fn number_at(index: usize) -> Option<u32> {
    u32::try_from(index).ok()?.checked_add(1)
}

/// `account`, or as much of it as is kept, with a sign that there was more.
fn in_short(account: &str) -> String {
    if account.chars().count() <= LONGEST_ACCOUNT {
        return account.to_owned();
    }
    let kept = account.chars().take(LONGEST_ACCOUNT - 1);
    kept.chain(['…']).collect()
}

impl Turns {
    pub(super) fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn turn(&self, number: TurnNumber) -> Option<&Turn> {
        self.all.get(index_of(number.get())?)
    }

    fn return_of(&self, number: ReturnNumber) -> Option<&Return> {
        self.returns.get(index_of(number.get())?)
    }

    /// The line that ends with `end`, the first turn first. Every turn goes on from an earlier one, so it
    /// has a beginning.
    fn line(&self, end: Option<TurnNumber>, of: fn(Lines) -> TurnNumber) -> Vec<TurnNumber> {
        let before = |number: &TurnNumber| self.turn(*number)?.after.map(of);
        let mut line: Vec<_> = successors(end, before).collect();
        line.reverse();
        line
    }

    pub(super) fn talk(&self) -> Vec<TurnNumber> {
        self.line(self.now.map(|now| now.talk), |lines| lines.talk)
    }

    pub(super) fn work(&self) -> Vec<TurnNumber> {
        self.line(self.now.map(|now| now.work), |lines| lines.work)
    }

    fn those<'a>(&'a self, line: &[TurnNumber]) -> impl Iterator<Item = &'a Turn> {
        line.iter().filter_map(|number| self.turn(*number))
    }

    /// What the turns of `line` were told, each of it once: words are told again when the work on them
    /// was cut short.
    pub(super) fn heard_in<'a>(&'a self, line: &[TurnNumber]) -> Vec<&'a SaidToRun> {
        let mut known = BTreeSet::new();
        let heard = self.those(line).flat_map(|turn| &turn.heard);
        heard.filter(|said| known.insert(&said.key)).collect()
    }

    pub(super) fn clarified_in<'a>(&'a self, line: &[TurnNumber]) -> Vec<&'a Exchange> {
        let turns = self.those(line);
        turns.flat_map(|turn| &turn.clarifications).collect()
    }

    /// The latest answers of the steps in `line`. What was said of an answer is known from the turn after
    /// it, so nothing is said yet of the last one.
    pub(super) fn answers_in(&self, line: &[TurnNumber]) -> Answers {
        let mut answers = Answers::default();
        for turn in self.those(line) {
            if let (Some(verdict), Some(answer)) = (&turn.judged, answers.read.last_mut()) {
                answer.verdict = Some(verdict.clone());
            }
            for answer in &turn.answers {
                answers.keep(answer.clone());
            }
        }
        answers
    }

    /// What the person who runs it had decided before the last turn of the talk.
    pub(super) fn decided(&self) -> &[Decided] {
        let last = self.now.and_then(|now| self.turn(now.talk));
        last.map_or(&[], |turn| &turn.decided)
    }

    /// How many of the words of the work its pull request does not show: they are the last ones, as the
    /// lines of any two turns are the same up to where they part.
    pub(super) fn unshown(&self) -> usize {
        let work = self.work();
        let shown = self.line(self.shown, |lines| lines.work);
        let both: Vec<_> = work
            .iter()
            .copied()
            .filter(|number| shown.contains(number))
            .collect();
        let shown = self.heard_in(&both).len().max(self.shown_before);
        self.heard_in(&work).len().saturating_sub(shown)
    }

    /// The highest number of an answer that a person was given to read in any turn.
    pub(super) fn last_answer(&self) -> u32 {
        let answers = self.all.iter().flat_map(|turn| &turn.answers);
        let numbers = answers.filter_map(|answer| match answer {
            Answered::Read(answer) => Some(answer.number),
            Answered::Unread(_) => None,
        });
        numbers.max().unwrap_or_default()
    }

    /// Notes that work of others came into the branch.
    pub(super) fn others_came_in(&mut self) {
        self.others = self.others.saturating_add(1);
    }

    /// Notes that its pull request shows all of the work.
    pub(super) fn are_shown(&mut self) {
        self.shown = self.now.map(|now| now.work);
    }

    /// Notes that something was done to the files after the run went back.
    pub(super) fn files_changed(&mut self) {
        self.since = self.since.map(|_| FilesSince::Changed);
    }

    /// Notes that an agent answered, and so knows where the run went back to.
    pub(super) fn is_told(&mut self) {
        self.since = None;
    }

    pub(super) const fn since(&self) -> Option<FilesSince> {
        self.since
    }

    pub(super) const fn intent(&self) -> Option<&GoingBack> {
        self.intent.as_ref()
    }

    /// Has the run go back as `going` says, in place of a return that was asked for before.
    pub(super) fn intend(&mut self, going: GoingBack) {
        self.let_go.push(going.request.said().key.clone());
        self.intent = Some(going);
    }

    pub(super) fn forget_the_intent(&mut self) {
        self.intent = None;
    }

    /// Whether the words sent under `key` were said to a turn, went with a return or asked for one.
    pub(super) fn know(&self, key: &SendingKey) -> bool {
        self.let_go.contains(key) || self.words().any(|said| said.key == *key)
    }

    /// What the person said that some turn heard, and what they ask to go back with.
    pub(super) fn words(&self) -> impl Iterator<Item = &SaidToRun> {
        let intent = self.intent.iter().map(|going| going.request.said());
        self.all.iter().flat_map(|turn| &turn.heard).chain(intent)
    }

    /// Where both lines ended at the place `to`.
    fn lines_at(&self, to: GoBackTo) -> Option<Lines> {
        match to {
            GoBackTo::After(turn) => self.turn(turn).map(|_| Lines {
                talk: turn,
                work: turn,
            }),
            GoBackTo::Before(number) => self.return_of(number).map(|one| one.before),
        }
    }

    /// The turn that the talk ended with at the place `to`.
    fn turn_at(&self, to: GoBackTo) -> Option<(usize, &Turn)> {
        let talk = self.lines_at(to)?.talk;
        Some((index_of(talk.get())?, self.turn(talk)?))
    }

    pub(super) fn files_of(&self, to: GoBackTo) -> Option<FilesOf> {
        let (commit, others) = match to {
            GoBackTo::After(turn) => self.turn(turn).map(|turn| (&turn.to, turn.others))?,
            GoBackTo::Before(number) => {
                let one = self.return_of(number)?;
                (&one.from, one.others)
            }
        };
        Some(if others == self.others {
            FilesOf::Can(commit.clone())
        } else {
            FilesOf::OthersCameIn
        })
    }

    /// Whether `going` leads to a place of the run, and brings back the files of that place or none.
    pub(super) fn lead(&self, going: &GoingBack) -> bool {
        let GoBack { to, files } = going.request.back();
        match (self.files_of(to), &going.put_back) {
            (Some(FilesOf::Can(commit)), Some(put_back)) => files && commit == put_back.to,
            (Some(FilesOf::Can(_) | FilesOf::OthersCameIn), None) => !files,
            (Some(FilesOf::OthersCameIn), Some(_)) | (None, _) => false,
        }
    }

    /// Whether something was said in the session of the turn at `index` after that turn: a later turn is in
    /// it, or an agent began to work there and did not finish.
    fn went_on_after(&self, index: usize, session: SessionNumber) -> bool {
        let mut later = self.all.iter().skip(index + 1);
        later.any(|later| later.session == session)
            || self.begun_after_their_turns.contains(&session)
    }

    /// Writes down the return that was asked for, which was done `at` this moment, and ends the lines where
    /// it leads. The step that the run stands on then, and what it was asked for; `None` when nothing
    /// was.
    pub(super) fn go_back(&mut self, at: OffsetDateTime) -> Option<(usize, GoingBack)> {
        let going = self.intent.take()?;
        let back = going.request.back();
        let before = self.now?;
        let there = self.lines_at(back.to)?;
        let turn = self.turn(there.talk)?;
        let place = turn.place;
        let files = match &going.put_back {
            Some(put_back) => &put_back.to,
            None => &going.from,
        };
        self.since = Some(if *files == turn.to {
            FilesSince::AsThen
        } else {
            FilesSince::Changed
        });
        self.returns.push(Return {
            at,
            back,
            from: going.from.clone(),
            others: self.others,
            before,
        });
        self.now = Some(Lines {
            talk: there.talk,
            work: if back.files { there.work } else { before.work },
        });
        Some((place, going))
    }

    /// Lets go of `said`, and remembers what no turn holds of it.
    pub(super) fn let_go_of<'a>(&mut self, said: impl IntoIterator<Item = &'a SaidToRun>) {
        for said in said {
            if !self.know(&said.key) {
                self.let_go.push(said.key.clone());
            }
        }
    }

    /// Whether these can be the turns of a run in `state` whose pipeline has this many `steps`. A turn goes
    /// on from earlier ones, what is named is there, and a run goes back only before it works again.
    pub(super) fn fit(&self, state: &State, steps: usize) -> bool {
        let is_there = |lines: Lines| {
            let ends = [lines.talk, lines.work];
            ends.iter().all(|number| self.turn(*number).is_some())
        };
        let goes_on = |(index, turn): (usize, &Turn)| {
            let is_earlier =
                |number: TurnNumber| index_of(number.get()).is_some_and(|before| before < index);
            turn.place < steps
                && turn
                    .after
                    .is_none_or(|after| is_earlier(after.talk) && is_earlier(after.work))
        };
        let leads_back = |(index, one): (usize, &Return)| {
            let leads = match one.back.to {
                GoBackTo::After(turn) => self.turn(turn).is_some(),
                GoBackTo::Before(number) => {
                    index_of(number.get()).is_some_and(|earlier| earlier < index)
                }
            };
            leads && is_there(one.before)
        };
        let waits = matches!(state, State::Preparing | State::WaitingForPerson(_));
        self.all.iter().enumerate().all(goes_on)
            && self.returns.iter().enumerate().all(leads_back)
            && self.now.is_some() != self.all.is_empty()
            && self.now.is_none_or(is_there)
            && self.shown.is_none_or(|shown| self.turn(shown).is_some())
            && self
                .intent
                .as_ref()
                .is_none_or(|going| waits && self.lead(going))
    }
}

impl Run {
    /// The run after `step`, as [`Run::after`] has it, with the turn written down that the agent ended by
    /// it. A turn ends with a finished answer: a question or an agent that broke off ends none, and neither
    /// does what the machine does itself, so this takes any step.
    ///
    /// The first turn holds all that the run heard and answered before it.
    ///
    /// # Errors
    /// [`StepRefused`] as [`Run::after`] has it.
    pub fn after_agent(
        &self,
        step: Step,
        spent: Spent,
        worked: Worked,
    ) -> Result<Self, StepRefused> {
        let ends = self.ends_a_turn(&step);
        let is_shown = matches!(step, Step::LeftAsItWas);
        let mut next = self.after(step, spent)?;
        if ends {
            let turn = self.turn_of(worked, &next);
            next.write_down(turn, self);
            if is_shown {
                next.turns.are_shown();
            }
        }
        Ok(next)
    }

    /// Whether `step` brings the finished answer of an agent.
    fn ends_a_turn(&self, step: &Step) -> bool {
        match step {
            Step::Implemented | Step::LeftAsItWas => true,
            Step::Explained { text, outcome, .. } => self.is_answered_by(text, outcome.as_ref()),
            // Git may have brought the two together by itself.
            Step::BroughtIn => matches!(self.state, State::Implementing(_)),
            Step::Assigned(_)
            | Step::AssignedIn { .. }
            | Step::Prepared(_)
            | Step::CutOff
            | Step::Asked(_)
            | Step::Answered(_)
            | Step::Told(_)
            | Step::TakenUp(_)
            | Step::LookOver(_)
            | Step::GoesBack(_)
            | Step::WentBack { .. }
            | Step::Conflicts(_)
            | Step::Checked(_)
            | Step::NothingToCheck
            | Step::Reviewed(_)
            | Step::Recheck
            | Step::Rebased(_)
            | Step::Published(_)
            | Step::AwaitsCi
            | Step::Unanswered
            | Step::Merged
            | Step::Closed
            | Step::HeldUp(_)
            | Step::Failed(_)
            | Step::Stopped => false,
        }
    }

    /// The turn that led from this run to `next`. What it was told is read here, as `next` may have it
    /// worked on again already.
    fn turn_of(&self, worked: Worked, next: &Self) -> Turn {
        let work = self.turns.work();
        let known = self.turns.answers_in(&self.turns.talk());
        let judged = match (known.read.last(), self.step_answers.last()) {
            (Some(before), Some(now)) if before.verdict.is_none() => now.verdict.clone(),
            _ => None,
        };
        let is_first = self.turns.now.is_none();
        let read = self.step_answers.iter().cloned().map(Answered::Read);
        let unread = self.unread_answers.iter().cloned().map(Answered::Unread);
        let inherited = read.chain(unread).filter(|_| is_first);
        Turn {
            session: worked.session,
            at: worked.at,
            place: self.place(),
            from: worked.from,
            to: worked.to,
            others: next.turns.others,
            after: self.turns.now,
            heard: self
                .heard_since(&work)
                .into_iter()
                .chain(&self.told)
                .cloned()
                .collect(),
            clarifications: self
                .clarified_since(&work)
                .chain(&self.exchange)
                .cloned()
                .collect(),
            judged,
            answers: inherited.chain(self.answered_in(next)).collect(),
            decided: self.decisions.clone(),
            account: in_short(&worked.account),
        }
    }

    /// The answer that led from this run to `next`, if its step answers in words.
    fn answered_in(&self, next: &Self) -> Option<Answered> {
        if !self.answers_in_words() {
            return None;
        }
        let number = |run: &Self| run.step_answers.last().map(|answer| answer.number);
        if number(next) == number(self) {
            next.unread_answers.last().cloned().map(Answered::Unread)
        } else {
            next.step_answers.last().cloned().map(Answered::Read)
        }
    }

    /// Has the run, which was `before`, go on from `turn`.
    fn write_down(&mut self, turn: Turn, before: &Self) {
        let Some(number) = number_at(self.turns.all.len()) else {
            return;
        };
        let Ok(number) = TurnNumber::new(number) else {
            return;
        };
        if self.turns.all.is_empty() {
            self.turns.shown_before = before.heard.len().saturating_sub(before.unshown);
        }
        self.turns.begun_after_their_turns.remove(&turn.session);
        self.turns.all.push(turn);
        self.turns.now = Some(Lines {
            talk: number,
            work: number,
        });
    }

    /// What an agent heard that no turn of `work`, the work of this run, holds: it asked something then,
    /// or no turns were written down.
    fn heard_since(&self, work: &[TurnNumber]) -> Vec<&SaidToRun> {
        let known: BTreeSet<_> = self
            .turns
            .heard_in(work)
            .into_iter()
            .map(|said| &said.key)
            .collect();
        let heard = self.heard.iter();
        heard.filter(|said| !known.contains(&said.key)).collect()
    }

    /// What was clarified that no turn of `work` holds. The clarifications of a run begin with those of its
    /// work.
    fn clarified_since(&self, work: &[TurnNumber]) -> impl Iterator<Item = &Exchange> {
        let known = self.turns.clarified_in(work).len();
        self.clarifications.iter().skip(known)
    }

    /// What an agent in the talk of this run heard, without what it is to work on now.
    pub(super) fn heard_in_talk(&self) -> Vec<&SaidToRun> {
        let mut heard = self.turns.heard_in(&self.turns.talk());
        heard.extend(self.heard_since(&self.turns.work()));
        let is_told = |said: &SaidToRun| self.told.iter().any(|told| told.key == said.key);
        heard.retain(|said| !is_told(said));
        heard
    }

    /// What was clarified in the talk of this run.
    pub(super) fn clarified_in_talk(&self) -> Vec<&Exchange> {
        let mut clarified = self.turns.clarified_in(&self.turns.talk());
        clarified.extend(self.clarified_since(&self.turns.work()));
        clarified
    }

    /// Whether the files hold work that the talk does not know.
    pub(super) fn holds_more_than_its_talk(&self) -> bool {
        let talk = self.turns.talk();
        self.turns.since == Some(FilesSince::Changed)
            || self
                .turns
                .work()
                .iter()
                .any(|number| !talk.contains(number))
    }

    /// What an agent that goes on from a return is told of the answer the run went back to: blank in a step
    /// that answers, whose answer it is told whole. `None` when no agent goes on from one.
    pub(super) fn went_back_to(&self) -> Option<&str> {
        self.turns.since?;
        if self.stands_on_an_answer() {
            return Some("");
        }
        let turn = self.turns.turn(self.turns.now?.talk)?;
        Some(&turn.account)
    }

    /// Notes that an agent begins to work in `session`. Until it finishes a turn there, the talk of that
    /// session holds more than its turns tell. Save the run before starting the process.
    pub fn agent_begins_in(&mut self, session: SessionNumber) {
        let turns = &mut self.turns;
        if turns.all.iter().any(|turn| turn.session == session) {
            turns.begun_after_their_turns.insert(session);
        }
    }

    /// Its last turns and returns, as others are told of them. A turn before a return is in the talk that
    /// goes on, in the files, in both or in neither.
    pub fn turns(&self) -> RunTurns {
        let (talk, work) = (self.turns.talk(), self.turns.work());
        let files = |to| match self.turns.files_of(to) {
            Some(FilesOf::Can(_)) => TurnFiles::Can,
            Some(FilesOf::OthersCameIn) | None => TurnFiles::OthersCameIn,
        };
        let turns = self.turns.all.iter().enumerate();
        let turns = turns.filter_map(|(index, turn)| {
            let number = TurnNumber::new(number_at(index)?).ok()?;
            Some(AgentTurn {
                number,
                session: turn.session,
                at: turn.at,
                files: files(GoBackTo::After(number)),
                left_talk: !talk.contains(&number),
                left_work: !work.contains(&number),
            })
        });
        let returns = self.turns.returns.iter().enumerate();
        let returns = returns.filter_map(|(index, one)| {
            let number = ReturnNumber::new(number_at(index)?).ok()?;
            Some(RunReturn {
                number,
                at: one.at,
                to: one.back.to,
                files: one.back.files,
                files_before: files(GoBackTo::Before(number)),
            })
        });
        // They are numbered by their places here, and each return leads back, so they are in order.
        RunTurns::new(turns.collect(), returns.collect()).unwrap_or_default()
    }

    /// Whether the files can become again what they were at the place `to`; `None` when the run never was
    /// there. They cannot once work of others came into the branch, which going back would undo. A turn
    /// that settled the conflicts with such work holds it.
    pub fn files_of(&self, to: GoBackTo) -> Option<FilesOf> {
        self.turns.files_of(to)
    }

    /// The session of the turn that the talk ended with at the place `to`; `None` when the run never was
    /// there.
    pub fn session_at(&self, to: GoBackTo) -> Option<SessionNumber> {
        self.turns.turn_at(to).map(|(_, turn)| turn.session)
    }

    /// The session in which the talk goes on from the place `to`: that of its last turn, as long as no
    /// later turn is in it, one that the run went back before included, and no agent began to work in it
    /// after that turn without finishing. `None` stands for a new one, as no program goes on from the middle
    /// of a talk, and for a place where the run never was.
    pub fn session_after(&self, to: GoBackTo) -> Option<SessionNumber> {
        let (index, turn) = self.turns.turn_at(to)?;
        (!self.turns.went_on_after(index, turn.session)).then_some(turn.session)
    }

    /// The beginning of what the agent answered in the turn that the talk ended with at the place `to`;
    /// `None` when the run never was there.
    pub fn account_at(&self, to: GoBackTo) -> Option<&str> {
        self.turns.turn_at(to).map(|(_, turn)| &*turn.account)
    }
}
