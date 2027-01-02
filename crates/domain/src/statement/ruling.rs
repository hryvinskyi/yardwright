//! Which check counts for a statement, and where the statement stands by it.

use time::{Duration, OffsetDateTime};

use super::check::{InForce, KeptCheck, StatementCheck};
use super::verdict::{AddressVerdict, DoubtReason, StatementState};
use crate::ids::CheckId;

/// For how long a check is shown that waits for its code to come into the default branch.
const SHOWN_WAITING: Duration = Duration::days(30);

/// A check with what the code says now about each of its addresses, in their order.
#[derive(Debug, Clone, Copy)]
pub struct JudgedCheck<'c> {
    pub kept: &'c KeptCheck,
    pub verdicts: &'c [AddressVerdict],
}

/// Where a statement stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ruling {
    pub state: StatementState,
    /// The check that decides it; none while none is in force.
    pub by: Option<CheckId>,
    /// The checks that wait for their code to come into the default branch, the latest first.
    pub awaits: Vec<CheckId>,
}

/// Whether a check comes into force when the default branch says this about its addresses. What a code graph never
/// has decides nothing.
pub fn takes_force(verdicts: &[AddressVerdict]) -> bool {
    verdicts.iter().all(|verdict| match verdict {
        AddressVerdict::Held | AddressVerdict::Uncertain(DoubtReason::NotInGraph) => true,
        AddressVerdict::Uncertain(_) | AddressVerdict::Changed(_) | AddressVerdict::Broken(_) => {
            false
        }
    })
}

fn worst(verdicts: &[AddressVerdict]) -> StatementState {
    let states = verdicts.iter().map(|verdict| verdict.state());
    states.max().unwrap_or(StatementState::Held)
}

impl StatementCheck {
    /// Whether it is of the same addresses as another one and looks at none of them less closely.
    fn is_as_strict_as(&self, other: &Self) -> bool {
        self.addresses.len() == other.addresses.len()
            && other.addresses.iter().all(|asked| {
                self.addresses
                    .iter()
                    .any(|own| own.is_of_the_same(asked) && own.proof.level >= asked.proof.level)
            })
    }
}

impl Ruling {
    /// Where a statement stands by its checks, in any order. `named` is what the code says about the addresses in
    /// its text, which decides while no check is in force.
    pub fn of(checks: &[JudgedCheck<'_>], named: &[AddressVerdict], now: OffsetDateTime) -> Self {
        let mut in_force: Vec<(&InForce, &JudgedCheck<'_>)> = checks
            .iter()
            .filter_map(|one| Some((one.kept.in_force.as_ref()?, one)))
            .collect();
        in_force.sort_by_key(|(force, one)| (force.at, one.kept.check.id));
        let last = in_force.last().map(|(_, one)| *one);
        let decides = last.map(|last| {
            // Code that went back to what an earlier check is of is the code of that check.
            let mut earlier = in_force.iter().rev().map(|(_, one)| *one);
            let holds = earlier.find(|one| {
                takes_force(one.verdicts) && one.kept.check.is_as_strict_as(&last.kept.check)
            });
            holds.unwrap_or(last)
        });
        let latest_in_force = in_force.iter().map(|(_, one)| one.kept.check.id).max();
        let mut awaits: Vec<CheckId> = checks
            .iter()
            .filter(|one| one.kept.in_force.is_none())
            .map(|one| &one.kept.check)
            .filter(|check| now - check.at <= SHOWN_WAITING && Some(check.id) > latest_in_force)
            .map(|check| check.id)
            .collect();
        awaits.sort_unstable_by(|one, other| other.cmp(one));
        let unchecked = match worst(named) {
            StatementState::Broken => StatementState::Broken,
            StatementState::Held
            | StatementState::Unconfirmed
            | StatementState::Uncertain
            | StatementState::Changed => StatementState::Unconfirmed,
        };
        Self {
            state: decides.map_or(unchecked, |one| worst(one.verdicts)),
            by: decides.map(|one| one.kept.check.id),
            awaits,
        }
    }
}

#[cfg(test)]
#[path = "ruling_tests.rs"]
mod tests;
