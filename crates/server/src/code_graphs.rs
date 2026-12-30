//! The graphs of code that a team shares: the file they are kept in, the use cases over it, and the
//! work that keeps the file in order.
//!
//! The file is apart from the database, and nothing in the database rests on it. A server whose file
//! cannot be used serves everything else, and one that begins with an empty file is filled again by the
//! next publications.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use thiserror::Error;

use yw_app::ports::Meaning;
use yw_code_store::{Purpose, Store, StoreError};
use yw_code_team::{
    Abandon, BeginPublication, Catalog, Dependencies, DescribeDefinitions, ExploreTeam, GoBack,
    ImpactOfBranches, MissingFacts, Publish, RestorePacks, ResumeChecks, SendPack, SweepSnapshots,
    TypeInTeam,
};

use crate::error::ApiError;
use crate::file_traffic::{self, FileTraffic, FileTrafficOptions};
use crate::hold::{DatabaseHold, HoldError};

mod lanes;
#[cfg(test)]
mod lanes_tests;
mod upkeep;

pub use upkeep::{CHECK_AGAIN, SWEEP_GRAPHS_EVERY, run_checks, run_graph_sweep};

/// How long one pack may be on its way.
pub const PACK_TIMEOUT: Duration = Duration::from_secs(30);

/// How much work on the graphs is done at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphLimits {
    /// How many answers are read at once.
    pub reads: usize,
    /// How many parts of publications are written or checked at once.
    pub writes: usize,
    /// How long work waits for its turn before it is refused.
    pub patience: Duration,
    /// The packs that are held in memory on their way in.
    pub packs_in: file_traffic::Lanes,
    /// The packs that are held in memory on their way out.
    pub packs_out: file_traffic::Lanes,
}

impl GraphLimits {
    /// The limits of a server. One publisher sends as many as four packs at once.
    pub const USUAL: Self = Self {
        reads: 4,
        writes: 1,
        patience: Duration::from_secs(3),
        packs_in: file_traffic::Lanes {
            all: 8,
            per_member: 4,
        },
        packs_out: file_traffic::Lanes {
            all: 8,
            per_member: 4,
        },
    };
}

impl Default for GraphLimits {
    fn default() -> Self {
        Self::USUAL
    }
}

/// Whether this server keeps graphs of code.
#[derive(Clone, Default)]
pub enum CodeGraphs {
    /// It was told not to.
    #[default]
    Off,
    /// Its file cannot be used.
    Unusable,
    /// It does.
    On(Arc<Graphs>),
}

/// The use cases over the file of the graphs, which no other server uses meanwhile.
pub struct Graphs {
    pub(crate) catalog: Catalog,
    pub(crate) begin: BeginPublication,
    pub(crate) send: SendPack,
    pub(crate) missing: MissingFacts,
    pub(crate) publish: Publish,
    pub(crate) abandon: Abandon,
    pub(crate) go_back: GoBack,
    pub(crate) restore: RestorePacks,
    pub(crate) explore: ExploreTeam,
    pub(crate) impact: ImpactOfBranches,
    pub(crate) type_at: TypeInTeam,
    /// The packs on their way.
    pub(crate) packs: FileTraffic,
    resume: ResumeChecks,
    sweep: SweepSnapshots,
    deps: Dependencies,
    _hold: DatabaseHold,
}

/// Why the file of the graphs cannot be used.
#[derive(Debug, Error)]
enum OpenError {
    #[error(transparent)]
    Hold(#[from] HoldError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl CodeGraphs {
    /// The use cases over the graphs.
    ///
    /// # Errors
    /// `code_graph_unavailable` with what the caller can have done about it.
    pub fn graphs(&self) -> Result<&Graphs, ApiError> {
        match self {
            Self::Off => Err(ApiError::code_graphs_off()),
            Self::Unusable => Err(ApiError::code_graphs_unusable()),
            Self::On(graphs) => Ok(graphs),
        }
    }

    /// Keeps the graphs in this file, which is made when there is none. When the file cannot be used,
    /// the log says why. Definitions are compared by the model of `meaning`, if it has one.
    pub fn open(
        app: &yw_app::Dependencies,
        file: &Path,
        limits: GraphLimits,
        meaning: Meaning,
    ) -> Self {
        match Graphs::open(app, file, limits, meaning) {
            Ok(graphs) => {
                tracing::info!(file = %file.display(), "the graphs of code are kept");
                Self::On(Arc::new(graphs))
            }
            Err(error) => {
                tracing::error!(
                    file = %file.display(),
                    error = %error,
                    cause = ?error,
                    "the file named by YW_CODE_DATABASE cannot be used, and everything but the graphs of code is served; it holds nothing but these graphs, so when it is damaged, move it away and start the server again, and the next publications fill a new one"
                );
                Self::Unusable
            }
        }
    }
}

impl Graphs {
    fn open(
        app: &yw_app::Dependencies,
        file: &Path,
        limits: GraphLimits,
        meaning: Meaning,
    ) -> Result<Self, OpenError> {
        let hold = DatabaseHold::take(file)?;
        let store = Arc::new(Store::open(file, Purpose::Team)?);
        let lanes = Arc::new(lanes::Lanes::new(limits));
        // The use cases share the list of the checks that are under way through clones of this one.
        let (reads, vectors) = (store.clone(), store.clone());
        let deps = Dependencies::new(app, store, reads, vectors, lanes, meaning);
        Ok(Self {
            catalog: Catalog::new(&deps),
            begin: BeginPublication::new(&deps),
            send: SendPack::new(&deps),
            missing: MissingFacts::new(&deps),
            publish: Publish::new(&deps),
            abandon: Abandon::new(&deps),
            go_back: GoBack::new(&deps),
            restore: RestorePacks::new(&deps),
            explore: ExploreTeam::new(&deps),
            impact: ImpactOfBranches::new(&deps),
            type_at: TypeInTeam::new(&deps),
            packs: FileTraffic::new(FileTrafficOptions {
                uploads: limits.packs_in,
                downloads: limits.packs_out,
                patience: limits.patience,
                timeout: PACK_TIMEOUT,
            }),
            resume: ResumeChecks::new(&deps),
            sweep: SweepSnapshots::new(&deps),
            deps,
            _hold: hold,
        })
    }

    /// The work that gives definitions the vectors by which they are found by meaning; none when
    /// the server has no model.
    pub fn describing(&self) -> Option<DescribeDefinitions> {
        DescribeDefinitions::new(&self.deps)
    }
}
