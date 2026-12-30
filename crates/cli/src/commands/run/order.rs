//! An order somebody gave in the browser, as this machine keeps it while it is carried out: a
//! directory of its own, `<state>/run-orders/<project>/<order>/`, that only its user can read.
//!
//! - `order.json`: what is to be done, under which key a run begins, and whose listener takes it;
//! - `started`: that its process was begun, written before the process is, so that no order begins a
//!   second one;
//! - `lock`: held by that process for as long as it lives, from the first thing it does;
//! - `word.json`: how the order went, said once;
//! - `output`: what the process printed. It stays here: no line of it is sent anywhere.

mod begin;
mod carrying;
mod dir;
mod said;

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use yw_domain::area::QualifiedArea;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_domain::run::RunReason;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::order::ItemDigest;
use yw_domain::run::pipeline::PipelineName;
use yw_domain::run::start_point::{
    Agreed, FromPull, NewBranchName, OpensAs, PullWay, StartsFrom, go_together,
};
use yw_domain::session::CheckoutToken;
use yw_run::RunKey;

use crate::failure::Failure;

pub(super) use begin::{may_begin, may_begin_beside};
pub(super) use carrying::{Carrying, carry_out};
pub(super) use dir::{OUTPUT, OrderDir, clear_old, output_in, private_dir};
pub(super) use said::{Refusal, SAID_THERE, places};

/// What is to be done, and the run it is done to or begins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Wanted {
    /// Begin a run of an item.
    Start {
        /// The item.
        item: ItemId,
        /// The areas its claim declares beside the item's own.
        areas: BTreeSet<QualifiedArea>,
        /// What the item said to the member who asked.
        seen: ItemDigest,
        /// The branch it works from; `None` for the one the settings name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<BranchName>,
        /// The profile whose agents do the work; `None` for those the settings name for every run.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<ProfileName>,
        /// The pipeline it follows; `None` for the one the labels of the item or the settings lead to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pipeline: Option<PipelineName>,
        /// Where it begins; `None` for its base.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<Box<StartsFrom>>,
        /// The name of its branch; `None` for the name yw gives.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<NewBranchName>,
        /// How it opens its pull request; `None` for the way the settings say.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opens: Option<OpensAs>,
        /// The key it begins under.
        run: RunKey,
    },
    /// Stop a run.
    Stop {
        /// The run.
        run: RunKey,
    },
    /// Have a run go on.
    Resume {
        /// The run.
        run: RunKey,
    },
    /// Bring what the base got into the branch of a run.
    BringInBase {
        /// The run.
        run: RunKey,
    },
}

impl Wanted {
    /// The run.
    pub(super) fn run(&self) -> &RunKey {
        match self {
            Self::Start { run, .. }
            | Self::Stop { run }
            | Self::Resume { run }
            | Self::BringInBase { run } => run,
        }
    }
}

/// The pull request that a run is to go on in, as whoever asked for the run saw it; none for a run that
/// begins from another run.
///
/// # Errors
/// The refusal of what this yw does not do: to begin from a pull request in any other way.
pub(super) fn goes_on_in(from: &StartsFrom) -> Result<Option<&FromPull>, Failure> {
    match from {
        StartsFrom::Pull(pull) if pull.agreed == Agreed::default() => match pull.way {
            PullWay::GoOn => Ok(Some(pull)),
            PullWay::Beside => Err(unknown()),
        },
        StartsFrom::Pull(_) => Err(unknown()),
        StartsFrom::Run(_) => Ok(None),
    }
}

/// Checks that what was chosen for a start goes together, as [`go_together`] says.
///
/// # Errors
/// The refusal with what does not fit.
pub(super) fn fit_together(
    base: Option<&BranchName>,
    from: Option<&StartsFrom>,
    branch: Option<&NewBranchName>,
    opens: Option<OpensAs>,
) -> Result<(), Failure> {
    go_together(base, from, branch, opens).map_err(|misfit| {
        let why = format!("No run was started: {misfit}.");
        Failure::refused("run_start_misfit", why)
    })
}

/// That an order asks for what this yw does not do.
pub(super) fn unknown() -> Failure {
    Failure::refused(
        "run_order_unknown",
        "This yw cannot do what the order asks: update it.",
    )
}

/// An order as it is written down.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Kept {
    /// The checkout it was given to: the listeners of one project share the directory.
    pub(super) listener: CheckoutToken,
    /// What is to be done.
    #[serde(flatten)]
    pub(super) wanted: Wanted,
}

/// How an order went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "word", rename_all = "snake_case")]
pub(super) enum Word {
    /// The run began, was stopped or goes on.
    Begun,
    /// It did not.
    Refused {
        /// Why.
        #[serde(flatten)]
        refusal: Refusal,
        /// Whether the sentence sends its reader to what the process printed.
        #[serde(default)]
        in_output: bool,
    },
}

impl Word {
    /// That the order was not carried out, and why.
    pub(super) fn refused(refusal: impl Into<Refusal>) -> Self {
        Self::Refused {
            refusal: refusal.into(),
            in_output: false,
        }
    }

    /// That nobody knows why the order was not carried out, and that `output` may tell.
    pub(super) fn unexplained(output: &str) -> Self {
        Self::Refused {
            refusal: format!(
                "Its process ended without saying why; what it printed is in {output}, in the state directory of yw on that machine."
            )
            .into(),
            in_output: true,
        }
    }

    /// Why it was not carried out, as the server is told; none when it was.
    pub(super) fn reason(&self) -> Option<RunReason> {
        match self {
            Self::Begun => None,
            Self::Refused { refusal, .. } => {
                RunReason::of(&refusal.why).or_else(|| RunReason::of("It was not carried out."))
            }
        }
    }

    /// Why it was not carried out, for whoever is at this machine; none when it was.
    pub(super) fn in_full(&self) -> Option<&str> {
        match self {
            Self::Begun => None,
            Self::Refused { refusal, .. } => Some(refusal.in_full()),
        }
    }
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
