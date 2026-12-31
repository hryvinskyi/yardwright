//! Where a run is asked to begin, and what it finds there.

use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_domain::run::start_point::{FromPull, NewBranchName, OpensAs, PullWay, StartsFrom};
use yw_run::RunKey;

use super::super::super::journal::Journal;
use super::super::super::journal::record::{Beginning, PullThen};
use super::super::super::order::{fit_together, may_go_on_beside, may_go_on_in};
use super::super::means::Means;
use super::super::passing::who_has;
use super::super::saved::principal;
use super::fork_code::ForkRuns;
use super::from_pull::{self, Asks, There};
use super::{PullChoice, from_run, written_here};
use crate::commands::check::Governed;
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// Where a run is asked to begin.
pub(super) enum Source {
    /// From its base.
    Base,
    /// From the work of another run of this machine.
    Run(RunKey),
    /// From a pull request as somebody saw it who ordered the run.
    Seen(FromPull),
    /// From a pull request that is only named.
    Named(PullChoice),
}

/// The start that asks for it.
pub(super) struct Asking<'a> {
    pub connection: &'a Connection,
    pub ctx: &'a Context,
    pub item: ItemId,
    pub fork_runs: &'a ForkRuns,
    /// The name its person chose for its branch.
    pub branch: Option<&'a NewBranchName>,
    pub opens: Option<OpensAs>,
}

/// What a run begins with there.
pub(super) struct Found {
    /// None for a run from its base.
    pub beginning: Option<Beginning>,
    /// What it works with, towards the base that the place has.
    pub means: Means,
    /// What to tell of its pull request.
    pub told: Option<String>,
}

impl Source {
    /// The place that an order says it is to begin `from`, or the pull request that is `named` here.
    pub fn of(from: Option<StartsFrom>, named: Option<PullChoice>) -> Self {
        match from {
            Some(StartsFrom::Pull(seen)) => Self::Seen(seen),
            Some(StartsFrom::Run(run)) => Self::Run(run),
            None => named.map_or(Self::Base, Self::Named),
        }
    }

    /// What is there now for a run that has these `means`.
    ///
    /// # Errors
    /// The refusal that says why no run begins there.
    pub async fn read(&self, means: Means, asking: &Asking<'_>) -> Result<Found, Failure> {
        match self {
            Self::Base => {
                means.have_a_base(asking.item)?;
                Ok(Found {
                    beginning: None,
                    means,
                    told: None,
                })
            }
            Self::Run(run) => {
                let runs = asking.connection.state.runs();
                let journal = Journal::of(runs, run, principal(asking.ctx));
                let (then, means) = from_run::read(&journal, means).await?;
                Ok(Found {
                    beginning: Some(Beginning::Run(then)),
                    means,
                    told: None,
                })
            }
            Self::Seen(seen) => asking.pull(&Asks::Elsewhere(seen), means).await,
            Self::Named(choice) => asking.pull(&Asks::Here(choice), means).await,
        }
    }
}

impl Asking<'_> {
    /// The pull request that it `asks` for.
    async fn pull(&self, asks: &Asks<'_>, means: Means) -> Result<Found, Failure> {
        let governed = Governed::of(self.connection, &self.connection.me)?;
        let protects = |branch: &BranchName| governed.protects(branch);
        let There { then, base, beside } =
            from_pull::read(asks, &means, self.fork_runs, protects).await?;
        alone_in(&then, self.connection, self.ctx)?;
        // A terminal names the pull request alone, so what it is comes with what was read.
        let from = StartsFrom::Pull(then.asked.clone());
        fit_together(None, Some(&from), self.branch, self.opens)?;
        let means = means.onto(&base)?;
        who_has(self.connection, self.item, &then).await?;
        Ok(Found {
            beginning: Some(Beginning::Pull(then)),
            means,
            told: beside,
        })
    }
}

/// Proves that no run of this machine that is not over is in the pull request `then`, where the new one is
/// to go on in it; what to tell of those that a newer yw wrote down and that may be there. A journal that
/// cannot be read names no pull request, so its run may be there as well, and nobody hears of it.
///
/// # Errors
/// The refusal that names the run that is there.
pub(super) fn alone_in(
    then: &PullThen,
    connection: &Connection,
    ctx: &Context,
) -> Result<Option<String>, Failure> {
    match then.asked.way {
        PullWay::Beside => Ok(None),
        PullWay::GoOn => {
            let (records, newer) = written_here(connection, ctx);
            may_go_on_in(&then.asked.pr, records)?;
            may_go_on_beside(&then.asked.pr, &newer)
        }
    }
}
