//! Changes that go out together: the order in which they are joined, what they are as one thing, and which
//! of them break it.
//!
//! A project names its changes and what each of them needs. Out of that comes an order, or all that is
//! wrong with it at once. A [`Candidate`] is the changes in their order on a base, with what they are
//! checked by and who gets the result. It is known by its content, so that what was found of one, or
//! allowed for it, is never taken for another.
//!
//! [`examine`] says whether a candidate holds. Where it does not, it looks for the fewest changes that show
//! the same failure together, and says how much of that is proven. What joins the changes and runs the
//! commands stands behind [`Trials`].
//!
//! [`publish`] brings an approved candidate to who gets it. It looks before it asks, asks once at most, and
//! goes on where an earlier run broke off. The program that does it stands behind [`Outside`], and what was
//! asked and what became of it is kept by a [`Ledger`].
//!
//! Nothing here reads a repository, starts a program or looks at a clock.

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

mod attempts;
mod change;
mod composition;
mod examining;
mod narrowing;
mod order;
mod publishing;
mod trial;

pub use attempts::still_telling;
pub use change::{Change, ChangeName, Need, Needed, NotAName, NotARevision, Revision};
pub use composition::{Candidate, CandidateId, Joined, NotAnId, Scenario, ScenarioError, Step};
pub use examining::{Examined, Found, Removal, Stopped, Verdict, examine};
pub use order::{Arranged, Problem, arrange};
pub use publishing::{
    Asking, Doubt, End, Fact, Fault, Ledger, LedgerError, Outside, Pauses, Publication, Requested,
    Same, Sameness, Seen, Standing, publish,
};
pub use trial::{Ahead, Attempt, Failure, Outcome, Purpose, StepEnd, StepRan, Tree, Trial, Trials};
