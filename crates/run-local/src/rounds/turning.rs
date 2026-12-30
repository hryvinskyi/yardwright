//! The turns of a run's agent, written down with the commits between which each did its work.

use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_run::sessions::{RunSessions, SessionNumber};
use yw_run::{Run, Spent, Step, Worked, Workplace};

use super::ends::{apply, apply_agents};
use super::{Progress, Rounds};

impl Rounds<'_> {
    /// The run of `progress` after the `step` that its agent came to, which began at the commit `from`. An
    /// agent of a run whose sessions nobody can be told of is in the first one.
    pub(super) fn after_its_agent(
        &self,
        place: &Workplace,
        progress: &Progress,
        from: Option<CommitSha>,
        step: Step,
        spent: Spent,
    ) -> Run {
        let to = match self.trees.head(place) {
            Ok(to) => to,
            Err(error) => {
                let why = error.diagnostic();
                tracing::debug!(%why, "the commit that a turn ended at could not be read");
                return apply(&progress.run, step, spent);
            }
        };
        let sessions = progress.sessions.as_ref();
        let worked = Worked {
            session: sessions.map_or(SessionNumber::FIRST, RunSessions::current),
            from: from.unwrap_or_else(|| to.clone()),
            to,
            account: progress.account_of(&step).to_owned(),
            at: OffsetDateTime::now_utc(),
        };
        apply_agents(&progress.run, step, spent, worked)
    }
}

impl Progress {
    /// What its agent answered, in short, when that led to `step`: the answer itself in a step that answers
    /// in words, or else what it said to those who run the work, or of the change where it said nothing to
    /// them.
    fn account_of<'a>(&'a self, step: &'a Step) -> &'a str {
        if let Step::Explained { text, .. } = step {
            text
        } else if self.reply.trim().is_empty() {
            &self.summary
        } else {
            &self.reply
        }
    }
}
