//! Why nothing was asked of a member's machine, or a machine was not given what was asked of it.

use thiserror::Error;

use yw_domain::handle::Handle;
use yw_domain::run::RunKey;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::order::{OrderRefusal, RunOrder};
use yw_domain::run::pipeline::PipelineName;
use yw_domain::session::HostName;

/// Why nothing was asked of a member's machine, or a machine was not given what was asked of it.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RunOrderRefused {
    /// The machine it is for does not listen.
    #[error("{}", nobody_listens(host.as_ref()))]
    NobodyListens {
        /// The machine, when yw knows which one it is.
        host: Option<HostName>,
    },
    /// The machine listens and cannot show or change how its runs work.
    #[error(
        "the yw on {host} is too old to show or change how runs work there; update it and start yw run listen again"
    )]
    SetupUnsupported {
        /// The machine.
        host: HostName,
    },
    /// The machine listens and cannot name its files.
    #[error(
        "the yw on {host} is too old to name the files there; update it and start yw run listen again"
    )]
    FilesUnsupported {
        /// The machine.
        host: HostName,
    },
    /// The machine names no such profile, or names it no more.
    #[error("{host} names no profile {profile} for its agents, so no run was started")]
    ProfileUnknown {
        /// The machine.
        host: HostName,
        /// The profile that was asked for.
        profile: ProfileName,
    },
    /// The machine offers no such pipeline, offers it no more, or its description does not fit.
    #[error("{host} offers no pipeline {pipeline} that a run can follow, so no run was started")]
    PipelineUnknown {
        /// The machine.
        host: HostName,
        /// The pipeline that was asked for.
        pipeline: PipelineName,
    },
    /// The same was asked already, or the run is asked to stop.
    #[error(
        "what you asked {host} to do here is still open; take it back, or wait until it is done"
    )]
    Open {
        /// The machine that was asked.
        host: HostName,
    },
    /// The run is over.
    #[error("run {run} is over, so there is nothing to stop or to go on with")]
    RunOver {
        /// The run.
        run: RunKey,
    },
    /// The machine is carrying it out.
    #[error("{host} is doing this already, so it cannot be taken back")]
    Taken {
        /// The machine.
        host: HostName,
    },
    /// It is not this checkout's to carry out or to answer, or no longer.
    #[error("this order is no longer there for this checkout to carry out")]
    Gone,
    /// It was taken without the key of the run it begins, or with one it has no use for.
    #[error("a start is taken with the key yw made for its run, and any other order with none")]
    Key,
    /// Another member holds the item.
    #[error("{holder} holds this item, so no run was started on it")]
    Held {
        /// Who holds it.
        holder: Handle,
    },
    /// The caller holds the item.
    #[error("you hold this item yourself, so no run was started on it; release it first")]
    OwnClaim,
    /// A run of the caller is at work on the item.
    #[error("your run {run}{} is at work on this item, so no other was started", on_host(host.as_ref()))]
    AtWork {
        /// The run.
        run: RunKey,
        /// The machine it works on, when its reports name one.
        host: Option<HostName>,
    },
    /// The item no longer says what it said when the run was asked for.
    #[error(
        "the item changed after you read it for this run, so the run was not started; look at the item and ask again"
    )]
    Changed,
}

impl RunOrderRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NobodyListens { .. } => "nobody_listens",
            Self::SetupUnsupported { .. } => "run_setup_unsupported",
            Self::FilesUnsupported { .. } => "files_unsupported",
            Self::ProfileUnknown { .. } => "run_profile_unknown",
            Self::PipelineUnknown { .. } => "run_pipeline_unknown",
            Self::Open { .. } => "run_order_open",
            Self::RunOver { .. } => "run_over",
            Self::Taken { .. } => "run_order_taken",
            Self::Gone => "run_order_gone",
            Self::Key => "invalid_request",
            Self::Held { .. } | Self::OwnClaim => "run_item_held",
            Self::AtWork { .. } => "run_at_work",
            Self::Changed => "run_item_changed",
        }
    }

    /// Why `order` was left as it is.
    pub(crate) fn of(refusal: OrderRefusal, order: &RunOrder) -> Self {
        let host = || order.host.clone();
        match refusal {
            OrderRefusal::Gone => Self::Gone,
            OrderRefusal::Key => Self::Key,
            OrderRefusal::Open => Self::Open { host: host() },
            OrderRefusal::Taken => Self::Taken { host: host() },
        }
    }
}

/// The sentence of a machine that does not listen.
fn nobody_listens(host: Option<&HostName>) -> String {
    let (nobody, there) = match host {
        Some(host) => (format!("{host} does not listen now"), "there"),
        None => (
            "no machine of yours listens for this now".to_owned(),
            "on it",
        ),
    };
    format!("{nobody}; start yw run listen {there} and ask again")
}

/// Where a run works, when its machine is known: ` on alice-mac`.
fn on_host(host: Option<&HostName>) -> String {
    host.map(|host| format!(" on {host}")).unwrap_or_default()
}
