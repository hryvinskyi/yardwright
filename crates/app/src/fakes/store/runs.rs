//! The managed runs of the in-memory store.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;

use yw_domain::ids::{ItemId, MemberId, ProjectId};
use yw_domain::retention::StepsPast;
use yw_domain::run::changes::{ChangedSoFar, RunChanges};
use yw_domain::run::listing::{NamedItem, RunBrief, RunLine};
use yw_domain::run::marks::{RunMarks, SessionNames};
use yw_domain::run::sessions::SessionNumber;
use yw_domain::run::step::{RunStep, StepId};
use yw_domain::run::words::KeptWords;
use yw_domain::run::{HelperWord, KeptRun, RunKey};

use super::MemoryTx;
use super::run_pictures::PicturesState;
use super::word_pictures::WordPicturesState;
use crate::ports::{
    RunChangeRows, RunListRows, RunMarkRows, RunRows, RunStepRows, RunWordRows, StepPage, StepsOf,
    StoreResult,
};

/// Every project's runs.
#[derive(Debug, Clone, Default)]
pub(super) struct RunsState {
    runs: BTreeMap<(ProjectId, RunKey), KeptRun>,
    steps: BTreeMap<(ProjectId, RunKey), Vec<RunStep>>,
    words: BTreeMap<(ProjectId, RunKey), KeptWords>,
    marks: BTreeMap<(ProjectId, RunKey), RunMarks>,
    /// What each run changed, with how many times that was told.
    changes: BTreeMap<(ProjectId, RunKey), (u64, RunChanges)>,
    pub(super) pictures: PicturesState,
    pub(super) word_pictures: WordPicturesState,
}

impl RunsState {
    /// The run as it is read: whether its steps are gone, and how much it changed, is told by what is
    /// kept of them.
    fn read(&self, project: ProjectId, run: &KeptRun) -> KeptRun {
        let mut run = run.clone();
        let key = (project, run.run.clone());
        run.steps.removed = run.steps.through > 0 && !self.steps.contains_key(&key);
        run.changed = self.changes.get(&key).map(|(told, changes)| ChangedSoFar {
            told: *told,
            tally: changes.tally(),
        });
        run
    }

    /// Whether the project has a run of that key.
    pub(super) fn has(&self, project: ProjectId, run: &RunKey) -> bool {
        self.runs.contains_key(&(project, run.clone()))
    }

    /// Every run something was said to, every one that told what it changed, every one its member
    /// marked, and every one with a picture of its story or for its agent.
    pub(super) fn with_more(&self) -> impl Iterator<Item = (ProjectId, &RunKey)> + '_ {
        let keys = self.words.keys().chain(self.changes.keys());
        let keys = keys.chain(self.marks.keys()).chain(self.pictures.runs());
        let keys = keys.chain(self.word_pictures.runs());
        keys.map(|(project, run)| (*project, run))
    }

    /// The runs of `member` in the project, or of everybody when there is none.
    fn of(
        &self,
        project: ProjectId,
        member: Option<MemberId>,
    ) -> impl Iterator<Item = &KeptRun> + '_ {
        let theirs = move |run: &KeptRun| member.is_none_or(|member| run.member == member);
        let kept = self.runs.iter().filter(move |((p, _), _)| *p == project);
        kept.map(|(_, run)| run).filter(move |run| theirs(run))
    }

    /// The member every run belongs to.
    pub(super) fn members(&self) -> impl Iterator<Item = (ProjectId, MemberId)> + '_ {
        self.runs.iter().map(|((p, _), run)| (*p, run.member))
    }

    /// Every item a run works on.
    pub(super) fn items(&self) -> impl Iterator<Item = (ProjectId, ItemId)> + '_ {
        self.runs
            .iter()
            .flat_map(|((p, _), run)| run.report.items.all().iter().map(|named| (*p, named.item)))
    }
}

#[async_trait]
impl RunRows for MemoryTx {
    async fn reported_run(
        &mut self,
        project: ProjectId,
        run: &RunKey,
    ) -> StoreResult<Option<KeptRun>> {
        let runs = &self.work.runs;
        let kept = runs.runs.get(&(project, run.clone()));
        Ok(kept.map(|kept| runs.read(project, kept)))
    }

    async fn save_reported_run(&mut self, project: ProjectId, run: &KeptRun) -> StoreResult<()> {
        self.work
            .runs
            .runs
            .insert((project, run.run.clone()), run.clone());
        Ok(())
    }

    async fn runs_on_items(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<Vec<KeptRun>> {
        let on_one = |run: &KeptRun| {
            let named = run.report.items.all();
            named.iter().any(|named| items.contains(&named.item))
        };
        let mut found: Vec<KeptRun> = self
            .work
            .runs
            .runs
            .iter()
            .filter(|((p, _), run)| *p == project && on_one(run))
            .map(|(_, run)| self.work.runs.read(project, run))
            .collect();
        found.sort_by_key(|run| Reverse(run.started_at));
        Ok(found)
    }

    async fn open_runs_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<KeptRun>> {
        let runs = &self.work.runs;
        let open = runs.of(project, Some(member));
        let open = open.filter(|run| run.ended_at.is_none());
        let mut found: Vec<KeptRun> = open.map(|run| runs.read(project, run)).collect();
        found.sort_by_key(|run| Reverse(run.started_at));
        Ok(found)
    }

    async fn delete_old_run_steps(
        &mut self,
        project: ProjectId,
        past: &StepsPast,
        most: u32,
    ) -> StoreResult<u64> {
        let RunsState {
            runs,
            steps,
            words,
            changes,
            pictures,
            word_pictures,
            marks: _,
        } = &mut self.work.runs;
        let old: Vec<_> = runs
            .iter()
            .filter(|(key, run)| {
                let is_old = match run.ended_at {
                    Some(ended) => ended < past.ended,
                    None => run.reported_at < past.silent,
                };
                key.0 == project && is_old
            })
            .map(|(key, run)| {
                let is_over = run.ended_at.is_some();
                let said = words.get(key);
                let stay = said.filter(|words| !is_over && words.said_at >= past.silent);
                let are_words_old = said.is_some() && stay.is_none();
                let stay = stay.map(|words| &words.said.key);
                let old_pictures = word_pictures.past(key, is_over, stay, past.silent);
                (key.clone(), are_words_old, old_pictures)
            })
            .filter(|(key, are_words_old, old_pictures)| {
                steps.contains_key(key)
                    || changes.contains_key(key)
                    || pictures.has_bytes(key)
                    || *are_words_old
                    || !old_pictures.is_empty()
            })
            .take(usize::try_from(most).unwrap_or(usize::MAX))
            .collect();
        for (key, are_words_old, old_pictures) in &old {
            steps.remove(key);
            changes.remove(key);
            pictures.let_bytes_go(key);
            word_pictures.delete(key, old_pictures);
            if *are_words_old {
                words.remove(key);
            }
        }
        Ok(u64::try_from(old.len()).unwrap_or(u64::MAX))
    }

    async fn delete_run_steps_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<()> {
        let RunsState {
            runs,
            steps,
            words,
            changes,
            pictures,
            word_pictures,
            marks: _,
        } = &mut self.work.runs;
        let stays = |key: &(ProjectId, RunKey)| {
            key.0 != project || runs.get(key).is_none_or(|run| run.member != member)
        };
        steps.retain(|key, _| stays(key));
        words.retain(|key, _| stays(key));
        word_pictures.retain(stays);
        changes.retain(|key, _| stays(key));
        pictures.retain(|key| {
            let story = runs.get(key).and_then(|run| run.report.story.as_ref());
            stays(key) || story.is_some_and(|story| story.shared)
        });
        for (key, run) in runs.iter_mut() {
            if key.0 == project && run.member == member {
                run.report.story.take_if(|story| !story.shared);
                run.report.spending = None;
                run.report.sessions = None;
                run.report.began = None;
                run.report.drift = None;
            }
        }
        Ok(())
    }
}

#[async_trait]
impl RunMarkRows for MemoryTx {
    async fn run_marks(
        &mut self,
        project: ProjectId,
        runs: &BTreeSet<RunKey>,
    ) -> StoreResult<BTreeMap<RunKey, RunMarks>> {
        let kept = &self.work.runs.marks;
        let marked = runs.iter().filter_map(|run| {
            let marks = kept.get(&(project, run.clone()))?;
            Some((run.clone(), marks.clone()))
        });
        Ok(marked.collect())
    }

    async fn save_run_marks(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        marks: &RunMarks,
    ) -> StoreResult<()> {
        let key = (project, run.clone());
        self.work.runs.marks.insert(key, marks.clone());
        Ok(())
    }

    async fn delete_run_notes_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<()> {
        let RunsState { runs, marks, .. } = &mut self.work.runs;
        for (key, marks) in marks.iter_mut() {
            if key.0 == project && runs.get(key).is_some_and(|run| run.member == member) {
                marks.note = None;
                marks.session_names = SessionNames::default();
            }
        }
        Ok(())
    }
}

impl MemoryTx {
    /// What the run works on, as the list names it.
    fn named_items(&self, project: ProjectId, run: &KeptRun) -> Vec<NamedItem> {
        let items = run.report.items.all().iter();
        let named = items.filter_map(|named| {
            let item = self.work.items.get(&(project, named.item))?;
            Some(NamedItem {
                id: item.id,
                title: item.title.to_string(),
                reference: item.external_ref.clone(),
            })
        });
        named.collect()
    }
}

#[async_trait]
impl RunListRows for MemoryTx {
    async fn run_lines(
        &mut self,
        project: ProjectId,
        member: Option<MemberId>,
    ) -> StoreResult<Vec<RunLine>> {
        let runs = &self.work.runs;
        let line = |run: &KeptRun| RunLine {
            run: run.run.clone(),
            member: run.member,
            turn: run.turn(),
            started_at: run.started_at,
            reported_at: run.reported_at,
            machine: run.report.machine.clone(),
            marks: RunMarks {
                note: None,
                ..(runs.marks.get(&(project, run.run.clone())).cloned()).unwrap_or_default()
            },
            items: Vec::new(),
        };
        Ok(runs.of(project, member).map(line).collect())
    }

    async fn items_of_run_lines(
        &mut self,
        project: ProjectId,
        member: Option<MemberId>,
    ) -> StoreResult<BTreeMap<RunKey, Vec<NamedItem>>> {
        let runs = self.work.runs.of(project, member);
        Ok(runs
            .map(|run| (run.run.clone(), self.named_items(project, run)))
            .collect())
    }

    async fn run_briefs(
        &mut self,
        project: ProjectId,
        runs: &BTreeSet<RunKey>,
    ) -> StoreResult<BTreeMap<RunKey, RunBrief>> {
        let kept = self.work.runs.of(project, None);
        let asked = kept.filter(|run| runs.contains(&run.run));
        Ok(asked
            .map(|run| {
                let brief = RunBrief {
                    standing: run.report.standing,
                    pipeline: run.report.pipeline.clone(),
                    items: self.named_items(project, run),
                };
                (run.run.clone(), brief)
            })
            .collect())
    }
}

/// Whether the step is of `session`, when only one is asked for.
fn is_of(step: &RunStep, session: Option<SessionNumber>) -> bool {
    session.is_none_or(|session| step.session.unwrap_or(SessionNumber::FIRST) == session)
}

#[async_trait]
impl RunStepRows for MemoryTx {
    async fn add_run_steps(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        steps: &[RunStep],
    ) -> StoreResult<()> {
        if !steps.is_empty() {
            let kept = self.work.runs.steps.entry((project, run.clone()));
            kept.or_default().extend_from_slice(steps);
        }
        Ok(())
    }

    async fn run_steps(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        whose: &StepsOf,
        session: Option<SessionNumber>,
        page: StepPage,
        most: u32,
    ) -> StoreResult<Vec<RunStep>> {
        let theirs = |step: &&RunStep| match whose {
            StepsOf::Agent => step.agent.is_none(),
            StepsOf::Helper(helper) => {
                let named: [Option<&StepId>; 2] = [step.agent.as_ref(), step.body.helper()];
                named.contains(&Some(helper))
            }
        };
        let kept = self.work.runs.steps.get(&(project, run.clone()));
        let steps: Vec<RunStep> = kept
            .into_iter()
            .flatten()
            .filter(theirs)
            .filter(|step| is_of(step, session))
            .filter(|step| match page {
                StepPage::Last => true,
                StepPage::Before(seq) => step.seq < seq,
                StepPage::After(seq) => step.seq > seq,
            })
            .cloned()
            .collect();
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        let passed_by = match page {
            StepPage::After(_) => 0,
            StepPage::Last | StepPage::Before(_) => steps.len().saturating_sub(most),
        };
        Ok(steps.into_iter().skip(passed_by).take(most).collect())
    }

    async fn run_helper_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        session: Option<SessionNumber>,
    ) -> StoreResult<Vec<HelperWord>> {
        let kept = self.work.runs.steps.get(&(project, run.clone()));
        let steps = kept.into_iter().flatten();
        Ok(steps
            .filter(|step| is_of(step, session))
            .filter_map(HelperWord::of)
            .collect())
    }
}

#[async_trait]
impl RunWordRows for MemoryTx {
    async fn run_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
    ) -> StoreResult<Option<KeptWords>> {
        let key = (project, run.clone());
        let runs = &self.work.runs;
        let Some(mut words) = runs.words.get(&key).cloned() else {
            return Ok(None);
        };
        words.said.pictures = runs.word_pictures.of_words(&key, &words.said.key)?;
        Ok(Some(words))
    }

    async fn save_run_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        words: &KeptWords,
    ) -> StoreResult<()> {
        let key = (project, run.clone());
        self.work.runs.word_pictures.name(&key, &words.said)?;
        self.work.runs.words.insert(key, words.clone());
        Ok(())
    }

    async fn delete_run_words(&mut self, project: ProjectId, run: &RunKey) -> StoreResult<()> {
        let key = (project, run.clone());
        if let Some(words) = self.work.runs.words.remove(&key) {
            let pictures = &mut self.work.runs.word_pictures;
            pictures.delete_of_words(&key, &words.said.key);
        }
        Ok(())
    }
}

#[async_trait]
impl RunChangeRows for MemoryTx {
    async fn run_changes(
        &mut self,
        project: ProjectId,
        run: &RunKey,
    ) -> StoreResult<Option<RunChanges>> {
        let kept = self.work.runs.changes.get(&(project, run.clone()));
        Ok(kept.map(|(_, changes)| changes.clone()))
    }

    async fn save_run_changes(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        changes: &RunChanges,
    ) -> StoreResult<()> {
        let key = (project, run.clone());
        let kept = &mut self.work.runs.changes;
        let told = kept.get(&key).map_or(1, |(told, _)| told + 1);
        kept.insert(key, (told, changes.clone()));
        Ok(())
    }
}
