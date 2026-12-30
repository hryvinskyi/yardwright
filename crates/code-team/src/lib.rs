//! Use cases of the code graphs a team shares: who may publish a snapshot, who may read one, and the
//! questions a member asks of it.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

mod access;
mod asking;
mod asks;
mod blocking;
mod branches;
mod budget;
mod catalogue;
mod checking;
mod chosen;
mod continuing;
mod dependencies;
mod describing;
mod error;
mod explore;
mod fragments;
mod going_back;
mod impact;
mod meaning;
mod project;
mod publishing;
mod related;
mod restore;
mod shelf;
mod sweep;

pub use asking::LEASE;
pub use asks::{Across, At, ExploreAsk, ImpactAsk, MOST_BYTES, TeamAnswer, TypeAsk};
pub use blocking::{Blocking, BlockingError, Job, Lane};
pub use branches::{BranchGround, DefaultBranch};
pub use catalogue::{Catalog, Catalogue, MoveEntry, RepositoryEntry, TargetEntry};
pub use checking::{Publish, PublishState, ResumeChecks};
pub use dependencies::Dependencies;
pub use describing::{DESCRIBE_BATCH, DescribeDefinitions, MOST_DESCRIBED};
pub use error::CodeError;
pub use explore::{ExploreTeam, TypeInTeam};
pub use going_back::GoBack;
pub use impact::{Before, BranchImpact, ImpactOfBranches, MissingBase, publish_command};
pub use publishing::{Abandon, BeginPublication, MissingFacts, PublicationView, SendPack};
pub use related::{Ground, RelatedItem, RelatedWork, Shared};
pub use restore::RestorePacks;
pub use sweep::{BRANCH_KEPT, SweepSnapshots};
pub use yw_code_engine::EngineError;

#[cfg(test)]
mod access_tests;
#[cfg(test)]
mod catalogue_tests;
#[cfg(test)]
mod checking_tests;
#[cfg(test)]
mod chosen_tests;
#[cfg(test)]
mod describing_tests;
#[cfg(test)]
mod explore_tests;
#[cfg(test)]
mod impact_tests;
#[cfg(test)]
mod meaning_tests;
#[cfg(test)]
mod publishing_tests;
#[cfg(test)]
mod restore_tests;
#[cfg(test)]
mod sweep_tests;
#[cfg(test)]
mod testing;
