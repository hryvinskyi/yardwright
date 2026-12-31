//! The project of the checkout, as it is looked at and as something of it is taken into the run settings for the
//! person who has the code of its terminal.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde::Serialize;
use yw_domain::item::SendingKey;
use yw_domain::run::commands::CommandsPart;
use yw_domain::run::machine_project::{
    ChoiceFault, ProjectAnswer, ProjectClosed, ProjectDigest, ProjectDraft, ProjectRefusal,
    StandingProject,
};
use yw_domain::run::story::plain_line;
use yw_run::RunKey;
use yw_run_local::{ChoiceRefused, Decided, Offers, UsualBase, as_rows};

use super::Setups;
use super::at_work::OpenRuns;
use super::changing::{COMPARES, Told, Unchanged, price_for};
use super::first::{NO_LOOK, Surveyed};
use super::made::Made;
use super::putting::{Despite, NotPut};
use crate::failure::{Failure, sentence};

/// How long a look may take. The listener asks for nothing meanwhile, and one that is silent for 45 seconds is
/// taken for gone.
const LOOKS_FOR: Duration = Duration::from_secs(10);

/// How much of an answer the proposals may take, in bytes, and how much each other list of it. All of them
/// together fit under the seal.
const PROPOSALS: usize = 128 * 1024;
const LIST: usize = 16 * 1024;

impl From<ProjectRefusal> for Unchanged<ProjectAnswer> {
    fn from(refusal: ProjectRefusal) -> Self {
        Self::Told(ProjectAnswer::Refused(refusal).into())
    }
}

impl From<ChoiceFault> for Unchanged<ProjectAnswer> {
    fn from(fault: ChoiceFault) -> Self {
        ProjectRefusal::Choice(fault).into()
    }
}

/// That the project is not shown, `why` for the terminal alone.
fn closed(closed: ProjectClosed, why: &str) -> Unchanged<ProjectAnswer> {
    let why = sentence(why);
    Unchanged::Told(Told {
        answer: ProjectAnswer::Closed(closed),
        news: Some(format!(
            "The project was to be shown in the browser, and was not: {why}"
        )),
    })
}

fn not_surveyed(why: &Failure) -> Unchanged<ProjectAnswer> {
    let is_look = why.code == NO_LOOK;
    let what = if is_look {
        ProjectClosed::NoLook
    } else {
        ProjectClosed::Unusable
    };
    closed(what, &why.message)
}

impl Setups {
    /// What the project proposes now. Its programs are looked for in the folders of `path`.
    pub(in super::super) fn project(&self, path: Option<&str>) -> Told<ProjectAnswer> {
        let told = self.surveyed().and_then(|surveyed| {
            let (_, standing) = self.shown(&surveyed, path)?;
            Ok(ProjectAnswer::Stands(Box::new(standing)).into())
        });
        told.unwrap_or_else(not_changed)
    }

    /// Takes into the run settings what a person says in the `draft`, who was shown the project that `seen`
    /// tells and makes the change `despite` the runs they name. One that was made under this `key` is not
    /// made again. The `runs` are looked for during the turn to change the files.
    pub(in super::super) fn take_of_project(
        &self,
        key: &SendingKey,
        seen: &ProjectDigest,
        draft: &ProjectDraft,
        despite: &BTreeSet<RunKey>,
        path: Option<&str>,
        runs: impl FnOnce() -> OpenRuns,
    ) -> Told<ProjectAnswer> {
        self.taken_of_project(key, seen, draft, despite, path, runs)
            .unwrap_or_else(not_changed)
    }

    fn taken_of_project(
        &self,
        key: &SendingKey,
        seen: &ProjectDigest,
        draft: &ProjectDraft,
        despite: &BTreeSet<RunKey>,
        path: Option<&str>,
        runs: impl FnOnce() -> OpenRuns,
    ) -> Result<Told<ProjectAnswer>, Unchanged<ProjectAnswer>> {
        let mut surveyed = self.surveyed()?;
        let (offers, standing) = self.shown(&surveyed, path)?;
        let stands = |standing| ProjectAnswer::Stands(Box::new(standing));
        if standing.made.contains(key) {
            return Ok(stands(standing).into());
        }
        if standing.digest != *seen {
            return Err(ProjectRefusal::Changed(Box::new(standing)).into());
        }
        let decided = offers
            .decide(draft, standing.base.as_deref())
            .map_err(not_decided)?;
        if decided.settings.is_none() && decided.answers.is_none() {
            return Ok(stands(standing).into());
        }
        let place = surveyed.place.as_ref();
        let place = place.ok_or_else(|| closed(ProjectClosed::NoLook, "it is in no repository"))?;
        let despite = Despite::These(despite);
        let put = surveyed.put_under(Some(key), place, &decided, &despite, runs, &self.principal);
        let in_the_way = match put {
            Ok(in_the_way) => in_the_way,
            Err(NotPut::Changed) => {
                let read = surveyed.read_beside(&self.principal);
                read.map_err(|why| not_surveyed(&why))?;
                let (_, standing) = self.shown(&surveyed, path)?;
                return Err(ProjectRefusal::Changed(Box::new(standing)).into());
            }
            Err(NotPut::Linked) => return Err(ProjectRefusal::Linked.into()),
            Err(NotPut::InTheWay(runs)) => return Err(ProjectRefusal::RunsAtWork(runs).into()),
            Err(NotPut::Failed(why)) => return Err(Unchanged::NotWritten(why)),
        };
        let news = news(&decided, surveyed.file.is_none(), &in_the_way);
        let (_, standing) = self.shown(&surveyed.after(decided), path)?;
        Ok(Told {
            answer: stands(standing),
            news,
        })
    }

    fn surveyed(&self) -> Result<Surveyed, Unchanged<ProjectAnswer>> {
        let top = self.dirs.main_work_tree();
        let top = top.ok_or_else(|| closed(ProjectClosed::NoLook, "it is in no work tree"))?;
        let surveyed = Surveyed::around(&top, &self.principal, LOOKS_FOR, |_| Ok(Vec::new()))
            .map_err(|why| not_surveyed(&why))?;
        if let Some(why) = &surveyed.unread {
            let why = format!("what was answered to yw init before is not known: {why}");
            return Err(closed(ProjectClosed::AnswersUnread, &why));
        }
        Ok(surveyed)
    }

    /// What was `surveyed`, as far as an answer holds it, and what is offered of that.
    fn shown<'a>(
        &self,
        surveyed: &'a Surveyed,
        path: Option<&str>,
    ) -> Result<(Offers<'a>, StandingProject), Unchanged<ProjectAnswer>> {
        let base = surveyed.base();
        let base = base.map_err(|why| closed(ProjectClosed::NoLook, &why.message))?;
        let base = base.and_then(|usual| match usual {
            UsualBase::Named { base, .. } if plain_line(&base) == base => Some(base),
            UsualBase::Named { .. }
            | UsualBase::Unknown(_)
            | UsualBase::AnyOf(_)
            | UsualBase::NoRemote => None,
        });
        let offers = surveyed.offers();
        let mut found = surveyed.found(&offers, path);
        found.not_read.proposals += fit(&mut found.proposals, PROPOSALS);
        found.not_read.components += fit(&mut found.components, LIST);
        let left = &mut found.not_read;
        let mut commands: Vec<_> = std::mem::take(&mut left.commands).into_iter().collect();
        let not_told = [
            fit(&mut found.not_named, LIST),
            fit(&mut found.questions, LIST),
            fit(&mut found.uncovered, LIST),
            fit(&mut left.files, LIST),
            fit(&mut left.repositories, LIST),
            fit(&mut commands, LIST),
        ];
        left.commands = commands.into_iter().collect::<BTreeMap<_, _>>();
        let offers = offers.first(found.proposals.len());
        let digest = offers.digest(base.as_deref());
        let digest = digest.map_err(|why| closed(ProjectClosed::NoLook, &why.to_string()))?;
        let standing = StandingProject {
            found,
            base,
            not_told: not_told.iter().sum(),
            digest,
            made: Made::beside(&self.settings).into_keys(),
        };
        Ok((offers, standing))
    }
}

fn not_changed(unchanged: Unchanged<ProjectAnswer>) -> Told<ProjectAnswer> {
    let not_written = ProjectAnswer::Refused(ProjectRefusal::NotWritten);
    unchanged.told("What runs execute here", not_written)
}

/// Leaves as many of the first `items` as take no more than `room` bytes as they travel; how many go.
fn fit<T: Serialize>(items: &mut Vec<T>, room: usize) -> usize {
    let mut taken: usize = 0;
    let fits = items.iter().take_while(|item| {
        let length = serde_json::to_vec(item).map_or(room, |text| text.len());
        // Each is followed by a comma.
        taken = taken.saturating_add(length).saturating_add(1);
        taken <= room
    });
    let fits = fits.count();
    let gone = items.len().saturating_sub(fits);
    items.truncate(fits);
    gone
}

fn not_decided(why: ChoiceRefused) -> Unchanged<ProjectAnswer> {
    match why {
        ChoiceRefused::Unknown(id) => ChoiceFault::Unknown(id).into(),
        ChoiceRefused::Open { id, commands: _ } => ChoiceFault::Open(id).into(),
        ChoiceRefused::IsThere { id, row: _ } => ChoiceFault::IsThere(id).into(),
        ChoiceRefused::NameTaken(name) => ChoiceFault::NameTaken(name).into(),
        ChoiceRefused::NoCheck => ChoiceFault::NoCheck.into(),
        ChoiceRefused::Field { row, refused } => ChoiceFault::Row { name: row, refused }.into(),
        ChoiceRefused::ByHand { why: _, lines } => {
            let rows = as_rows(&lines);
            ProjectRefusal::ByHand { rows }.into()
        }
        ChoiceRefused::Settings(why) => {
            Unchanged::NotWritten(format!("no run could follow the settings: {why}"))
        }
    }
}

/// What the terminal says of what was `decided`, once it is written although it is in the way of the runs
/// `in_the_way`; `None` when the settings stay as they are. A command can hold what is not for a terminal's
/// history, so the parts are named alone.
fn news(decided: &Decided, is_first: bool, in_the_way: &BTreeSet<RunKey>) -> Option<String> {
    decided.settings.as_ref()?;
    let parts: BTreeSet<CommandsPart> = decided.lines.iter().map(|line| line.part).collect();
    let parts: Vec<_> = parts.iter().map(|part| part.as_str()).collect();
    let done = if is_first {
        "The run settings of this checkout were made in the browser, of what the project proposes"
    } else {
        "What runs execute here was changed from the browser, by what the project proposes"
    };
    Some(format!(
        "{done}: {}. Every run that starts from now on works so, from this terminal too.{}",
        parts.join(", "),
        price_for(in_the_way, COMPARES)
    ))
}

#[cfg(test)]
#[path = "project_tests.rs"]
mod tests;
