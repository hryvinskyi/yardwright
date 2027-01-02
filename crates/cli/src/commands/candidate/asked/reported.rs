//! What came of checking one candidate, as its report in the browser says it.

use std::path::{Path, PathBuf};

use yw_candidate::{
    CandidateId, ChangeName, Failure, Outcome, Purpose, Removal, Revision, StepEnd, StepRan,
    Stopped, Tree, Trial, Verdict,
};
use yw_domain::commit::CommitSha;
use yw_domain::item::{ExternalRef, ItemKey};
use yw_domain::proposal::CandidateDigest;
use yw_domain::run::candidates::{
    BlockersKnown, BrokenBy, CandidateReport, ChangePlaces, FirstOf, LeftOutChange, OutputTail,
    PrintedTail, ReportedBase, ReportedCandidate, ReportedChange, ReportedFailure, ReportedMachine,
    ReportedNeed, ReportedTrial, ReportedVerdict, SearchEnd, ShortLine, TrialOutcome, TrialPurpose,
    Unproven,
};
use yw_domain::run::foreign_line::ForeignLine;

use super::super::composing::LeftOut;
use super::super::findings::failing;
use super::super::items::BlockersRead;
use super::super::journal::{Journal, broken};
use super::super::printed::end_of;
use super::super::record::Record;
use super::super::reproducing::by_git;
use super::super::shown::ShownChange;
use crate::commands::kept::Unread;
use crate::commands::said::{places, without_paths};
use crate::context::Context;

/// How many bytes of what a command printed are looked at for the end that is told: twice as many as that can
/// have, since a part of them can be sequences for a terminal, which are not told.
const LOOKED_AT: u64 = 32 * 1024;

/// Why there is no report.
pub(super) enum Untold {
    /// A newer yw may mean something else by the record.
    Newer,
    /// The record is not what yw writes.
    Broken,
    /// It has more changes than a report holds.
    TooManyChanges,
}

impl From<Unread> for Untold {
    fn from(unread: Unread) -> Self {
        match unread {
            Unread::Newer => Self::Newer,
            Unread::Broken { .. } => Self::Broken,
        }
    }
}

impl Untold {
    /// What is said of it for the candidate `id`. It quotes nothing of the record.
    pub(super) fn words(&self, id: &CandidateId) -> String {
        let broken = broken(id);
        let id = id.short();
        match self {
            Self::Newer => format!(
                "Candidate {id} was checked by a newer yw. Update yw to read what came of it."
            ),
            Self::Broken => broken,
            Self::TooManyChanges => {
                let most = ReportedCandidate::MAX_CHANGES;
                format!(
                    "Candidate {id} has more than {most} changes, and a page is told of {most} at most. \
                     yw candidate report {id} shows them all."
                )
            }
        }
    }
}

/// The report of the `candidate` by its `record`, whose outputs are in `journal`.
pub(super) fn reported(
    candidate: &CandidateDigest,
    record: &Record,
    journal: &Journal,
    ctx: &Context,
) -> Result<CandidateReport, Untold> {
    let shown = &record.candidate;
    if shown.changes.len() > ReportedCandidate::MAX_CHANGES {
        return Err(Untold::TooManyChanges);
    }
    let places = Places {
        changes: &shown.changes,
        hidden: places(ctx),
    };
    let earlier = record
        .trials
        .len()
        .saturating_sub(ReportedCandidate::MAX_TRIALS);
    let last = record.trials.iter().skip(earlier);
    let verdict = record.verdict.as_ref();
    let changes = shown.changes.iter().map(change);
    let left_out = shown.left_out.iter().map(|one| places.left_out(one));
    let left_out: Vec<LeftOutChange> = left_out.collect::<Result<_, _>>()?;
    let machine = &record.machine;
    let told = ReportedCandidate {
        candidate: candidate.clone(),
        name: ForeignLine::of(&shown.name),
        recipient: ForeignLine::of(&shown.recipient),
        base: ReportedBase {
            name: ForeignLine::of(&shown.base.name),
            commit: commit(&shown.base.revision)?,
        },
        commit: record.whole().map(commit).transpose()?,
        changes: changes.collect::<Result<_, _>>()?,
        needs: FirstOf::of(places.needs()),
        blockers: match shown.blockers_read {
            BlockersRead::NoItems => BlockersKnown::NoItems,
            BlockersRead::All => BlockersKnown::All,
            BlockersRead::Some => BlockersKnown::Some,
        },
        in_base: FirstOf::of(shown.in_base.iter().map(|one| line_of(&one.name))),
        left_out: FirstOf::of(left_out),
        prepared_by: names(&shown.prepare),
        checked_by: names(&shown.checks),
        most_trials: shown.most_trials,
        minutes: u32::try_from(shown.most_seconds.div_ceil(60)).unwrap_or(u32::MAX),
        machine: ReportedMachine {
            name: ForeignLine::of(&machine.name),
            system: ForeignLine::of(&machine.system),
            git: ForeignLine::of(&machine.git),
        },
        began_at: record.began_at,
        tried_at: record.tried_at,
        trials: last
            .map(|one| places.trial(one))
            .collect::<Result<_, _>>()?,
        earlier_trials: count(earlier),
        verdict: verdict
            .map(|verdict| places.verdict(verdict, record))
            .transpose()?,
        printed: printed(record, journal, ctx),
        reproduce: reproduced(record),
        may_go_on: record.may_go_on(),
        has_items: record.has_items_to_tell(),
    };
    CandidateReport::new(told).map_err(|_| Untold::Broken)
}

/// What the parts of a report are told by: a change by its place in the candidate, and a file of the machine by
/// its name alone.
struct Places<'a> {
    changes: &'a [ShownChange],
    hidden: Vec<PathBuf>,
}

impl Places<'_> {
    fn find(&self, name: &ChangeName) -> Option<u16> {
        let place = self
            .changes
            .iter()
            .position(|change| change.name == *name)?;
        u16::try_from(place).ok()
    }

    fn of(&self, name: &ChangeName) -> Result<u16, Untold> {
        self.find(name).ok_or(Untold::Broken)
    }

    fn all<'n, C: FromIterator<u16>>(
        &self,
        names: impl IntoIterator<Item = &'n ChangeName>,
    ) -> Result<C, Untold> {
        names.into_iter().map(|name| self.of(name)).collect()
    }

    fn picked<'n>(
        &self,
        names: impl IntoIterator<Item = &'n ChangeName>,
    ) -> Result<ChangePlaces, Untold> {
        ChangePlaces::new(self.all(names)?).map_err(|_| Untold::Broken)
    }

    /// Which of them cannot be joined without another. What the base holds already is no change of the
    /// candidate, so nothing is said of a change that needs it.
    fn needs(&self) -> impl Iterator<Item = ReportedNeed> {
        self.changes.iter().flat_map(|change| {
            change.needs.iter().filter_map(|need| {
                Some(ReportedNeed {
                    change: self.find(&change.name)?,
                    needs: self.find(&need.change)?,
                    known_from: ShortLine::of(&need.known_from),
                })
            })
        })
    }

    fn left_out(&self, change: &LeftOut) -> Result<LeftOutChange, Untold> {
        let brought_by: Vec<u16> = self.all(&change.brought_by)?;
        Ok(LeftOutChange {
            name: line_of(&change.name),
            commits: count(change.commits),
            still_in: count(change.still_in),
            brought_by: FirstOf::of(brought_by),
        })
    }

    fn trial(&self, trial: &Trial) -> Result<ReportedTrial, Untold> {
        Ok(ReportedTrial {
            number: trial.number,
            purpose: match trial.purpose {
                Purpose::Whole => TrialPurpose::Whole,
                Purpose::WholeAgain => TrialPurpose::WholeAgain,
                Purpose::Base => TrialPurpose::Base,
                Purpose::Narrowing => TrialPurpose::Narrowing,
                Purpose::FoundAgain => TrialPurpose::FoundAgain,
            },
            changes: self.all(&trial.changes)?,
            in_used_tree: match trial.tree {
                Tree::Clean => false,
                Tree::Used => true,
            },
            seconds: seconds(&trial.outcome),
            outcome: self.outcome(trial)?,
        })
    }

    fn outcome(&self, trial: &Trial) -> Result<TrialOutcome, Untold> {
        Ok(match &trial.outcome {
            Outcome::Ran { .. } => {
                let mut failing = failing(trial);
                let Some(first) = failing.next() else {
                    return Ok(TrialOutcome::Passed);
                };
                let step = ShortLine::of(&first.step);
                let others = count(failing.count());
                match &first.end {
                    StepEnd::Passed => TrialOutcome::Passed,
                    StepEnd::NotStarted => TrialOutcome::NotStarted { step, others },
                    StepEnd::Failed { how } => TrialOutcome::Failed {
                        step,
                        how: ShortLine::of(how),
                        others,
                    },
                }
            }
            Outcome::Joined { .. } => TrialOutcome::Joined,
            Outcome::Conflict { change, files } => TrialOutcome::Conflict {
                change: self.of(change)?,
                files: names(files),
            },
            Outcome::NoAnswer { why } => TrialOutcome::NoAnswer {
                why: ShortLine::of(&without_paths(why, &self.hidden)),
            },
        })
    }

    fn verdict(&self, verdict: &Verdict, record: &Record) -> Result<ReportedVerdict, Untold> {
        Ok(match verdict {
            Verdict::Passed => ReportedVerdict::Passed,
            Verdict::NoAnswer { why } => ReportedVerdict::NoAnswer {
                why: ForeignLine::of(&without_paths(why, &self.hidden)),
            },
            Verdict::Unsteady { failure, changes } => ReportedVerdict::Unsteady {
                failure: self.failure(failure)?,
                changes: self.all(changes)?,
            },
            Verdict::BaseFails { failure } => ReportedVerdict::BaseFails {
                failure: self.failure(failure)?,
            },
            Verdict::Broken {
                failure,
                also_failed,
                found,
            } => {
                let removals = record.removals().into_iter();
                let without = removals.map(|changes| self.picked(changes));
                let without: Vec<ChangePlaces> = without.collect::<Result<_, _>>()?;
                let unproven = found.unproven.iter().map(|one| self.unproven(one));
                let unproven: Vec<Unproven> = unproven.collect::<Result<_, _>>()?;
                ReportedVerdict::Broken(Box::new(BrokenBy {
                    failure: self.failure(failure)?,
                    also_failed: names(also_failed),
                    changes: self.all(&found.changes)?,
                    needed: self.all(&found.needed)?,
                    comes_back: found.comes_back,
                    unproven: FirstOf::of(unproven),
                    without: FirstOf::of(without),
                    stopped: found.stopped.map(|stopped| match stopped {
                        Stopped::Trials => SearchEnd::Trials,
                        Stopped::Time => SearchEnd::Time,
                        Stopped::NoAnswers => SearchEnd::NoAnswers,
                    }),
                }))
            }
        })
    }

    fn unproven(&self, removal: &Removal) -> Result<Unproven, Untold> {
        Ok(Unproven {
            without: self.picked(&removal.without)?,
            trial: removal.trial,
        })
    }

    fn failure(&self, failure: &Failure) -> Result<ReportedFailure, Untold> {
        Ok(match failure {
            Failure::Step { step, has_started } => ReportedFailure::Step {
                step: ShortLine::of(step),
                has_started: *has_started,
            },
            Failure::Conflict { change } => ReportedFailure::Conflict {
                change: self.of(change)?,
            },
        })
    }
}

fn change(change: &ShownChange) -> Result<ReportedChange, Untold> {
    Ok(ReportedChange {
        name: line_of(&change.name),
        revision: commit(&change.revision)?,
        title: ShortLine::of(&change.title),
        item: change.item.as_deref().and_then(item),
        adds: count(change.adds),
    })
}

/// The work item that `text` names; none for one that a reader could take for another.
fn item(text: &str) -> Option<ItemKey> {
    let key = ItemKey::parse(text).ok()?;
    let is_seen = match key {
        ItemKey::Local(_) => true,
        ItemKey::External(_) => ExternalRef::parse_seen(text).is_ok(),
    };
    is_seen.then_some(key)
}

fn commit(revision: &Revision) -> Result<CommitSha, Untold> {
    CommitSha::parse_full(revision.as_str()).map_err(|_| Untold::Broken)
}

fn line_of(name: &ChangeName) -> ShortLine {
    ShortLine::of(name.as_str())
}

fn names<const MOST: usize>(names: &[String]) -> FirstOf<ShortLine, MOST> {
    FirstOf::of(names.iter().map(|name| ShortLine::of(name)))
}

fn count(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// How many seconds the commands of a trial took together, to the nearest one.
fn seconds(outcome: &Outcome) -> u32 {
    let steps = match outcome {
        Outcome::Ran { steps, .. } => steps.as_slice(),
        Outcome::Joined { .. } | Outcome::Conflict { .. } | Outcome::NoAnswer { .. } => &[],
    };
    let took = steps
        .iter()
        .fold(0, |all: u64, step| all.saturating_add(step.took_ms));
    u32::try_from(took.saturating_add(500) / 1000).unwrap_or(u32::MAX)
}

/// The ends of what commands printed that failed: those by which a reader tells whether two trials failed for
/// the same reason, and then those of the other commands that failed when all changes were tried last.
fn printed(record: &Record, journal: &Journal, ctx: &Context) -> Vec<PrintedTail> {
    let mut failures = record.shown_failures();
    let named = failures.first().map(|(_, ran)| ran.step.as_str());
    let all = &record.candidate.changes;
    let mut trials = record.trials.iter().rev();
    let last = trials.find(|trial| trial.changes.iter().eq(all.iter().map(|one| &one.name)));
    let others = last.into_iter().flat_map(|trial| {
        let others = failing(trial).filter(|ran| Some(ran.step.as_str()) != named);
        others.map(move |ran| (trial, ran))
    });
    failures.extend(others);
    let outputs = journal.outputs(&record.outputs);
    let ends = failures.into_iter();
    ends.filter_map(|(trial, ran)| printed_in(trial, ran, &outputs, ctx))
        .take(ReportedCandidate::MAX_PRINTED)
        .collect()
}

/// The end of what the command `ran` printed in the `trial`; none when the file with it is gone.
fn printed_in(trial: &Trial, ran: &StepRan, outputs: &Path, ctx: &Context) -> Option<PrintedTail> {
    let file = outputs.join(ran.output.as_ref()?);
    let (end, has_more) = end_of(&file, LOOKED_AT).ok()?;
    // What was looked at begins in the middle of a line, or of a sequence that colours it. A last line that
    // is longer than all of it is told as it is.
    let whole_lines = end.split_once('\n').filter(|_| has_more);
    let whole_lines = whole_lines.map(|(_, rest)| OutputTail::of(rest));
    let whole_lines = whole_lines.filter(|(tail, _)| !tail.as_str().trim().is_empty());
    let (tail, is_cut) = whole_lines.unwrap_or_else(|| OutputTail::of(&end));
    Some(PrintedTail {
        trial: trial.number,
        step: ShortLine::of(&ran.step),
        how: ShortLine::of(match &ran.end {
            StepEnd::Passed => "passed",
            StepEnd::NotStarted => "could not be started",
            StepEnd::Failed { how } => how,
        }),
        tail,
        is_cut: is_cut || has_more,
        file: ForeignLine::of(&as_the_person_names(&file, ctx)),
    })
}

/// The path of `file`, with `~` in place of the home directory of the person.
fn as_the_person_names(file: &Path, ctx: &Context) -> String {
    let home = ctx.var("HOME").filter(|home| !home.is_empty());
    let within = home.and_then(|home| file.strip_prefix(home).ok());
    within.map_or_else(
        || file.display().to_string(),
        |within| format!("~/{}", within.display()),
    )
}

/// The commands of Git that make the tree in which the failure shows; none when they are more, or longer, than
/// a report holds.
fn reproduced(record: &Record) -> Vec<ForeignLine> {
    let lines = by_git(record);
    if lines.len() > ReportedCandidate::MAX_LINES {
        return Vec::new();
    }
    let lines = lines.iter().map(|line| ForeignLine::parse(line));
    lines.collect::<Result<_, _>>().unwrap_or_default()
}
