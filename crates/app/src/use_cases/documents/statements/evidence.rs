//! What a statement rests on, put together from its text, from what somebody offers and from the code graphs.

use std::collections::{BTreeMap, BTreeSet};

use yw_domain::commit::CommitSha;
use yw_domain::repo::RepoId;
use yw_domain::statement::{
    AddressText, AddressVerdict, CheckLevel, CheckedAddress, CodeNow, CodeProof, DoubtReason,
    GoneReason, ProofSource,
};

use crate::error::{AddressFault, Lack, StatementRefused};
use crate::ports::{AddressAnswer, AddressAsked, FoundAddress, Holds};

/// The most addresses that one check holds.
const MOST_ADDRESSES: usize = 200;

/// An address on which whoever checks a statement says that it rests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferedAddress {
    pub asked: AddressAsked,
    /// What their machine saw there, in the commit that the request names for the repository.
    pub seen: Option<SeenAddress>,
}

/// What a machine saw at an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenAddress {
    /// From the root of the repository.
    pub path: String,
    pub symbol: Option<String>,
    pub proof: CodeProof,
}

/// The addresses of a statement before anybody has looked where they lead.
#[derive(Debug)]
pub(super) struct Claimed {
    addresses: Vec<OfferedAddress>,
    /// How many of them were offered. The others, behind them, are only written in the paragraph.
    offered: usize,
    /// The commits that the machine looked at.
    commits: BTreeMap<RepoId, CommitSha>,
}

fn invalid(address: &AddressText, fault: AddressFault) -> StatementRefused {
    StatementRefused::AddressInvalid {
        address: address.clone(),
        fault,
    }
}

/// The level on which an offered address is looked at.
fn level_of(offered: &OfferedAddress) -> Option<CheckLevel> {
    let seen = offered.seen.as_ref().map(|seen| seen.proof.level);
    let by_ends = offered
        .asked
        .reaches
        .as_ref()
        .map(|_| CheckLevel::Behaviour);
    offered.asked.level.or(seen).or(by_ends)
}

impl Claimed {
    /// What the statement rests on: what is offered, and every address `written` in the paragraph that is not
    /// offered and not `left_out`.
    pub(super) fn of(
        written: &BTreeSet<AddressText>,
        offered: Vec<OfferedAddress>,
        left_out: &BTreeSet<AddressText>,
        commits: &BTreeMap<RepoId, CommitSha>,
    ) -> Result<Self, StatementRefused> {
        if let Some(address) = left_out.difference(written).next() {
            return Err(invalid(address, AddressFault::NotInParagraph));
        }
        let mut covered: BTreeSet<AddressText> = left_out.clone();
        let mut given = BTreeSet::new();
        let mut addresses = offered;
        for one in &mut addresses {
            let level = level_of(one);
            let AddressAsked {
                written,
                reaches,
                repo,
                ..
            } = &one.asked;
            if left_out.contains(written) {
                return Err(invalid(written, AddressFault::LeftOutToo));
            }
            if !given.insert((written.clone(), reaches.clone(), repo.clone())) {
                return Err(invalid(written, AddressFault::Twice));
            }
            let is_of_behaviour = level == Some(CheckLevel::Behaviour);
            if is_of_behaviour != reaches.is_some() {
                return Err(invalid(written, AddressFault::LevelOfCall));
            }
            let seen_on = one.seen.as_ref().map(|seen| seen.proof.level);
            if seen_on.is_some() && seen_on != level {
                return Err(invalid(written, AddressFault::OtherLevel));
            }
            let has_commit = (repo.as_ref()).is_some_and(|repo| commits.contains_key(repo));
            if one.seen.is_some() && !has_commit {
                return Err(invalid(written, AddressFault::NoCommit));
            }
            // The proof of a call is of both functions.
            covered.insert(written.clone());
            covered.extend(reaches.clone());
            one.asked.level = level;
        }
        let offered = addresses.len();
        let others = written.difference(&covered).map(|written| OfferedAddress {
            asked: AddressAsked {
                written: written.clone(),
                reaches: None,
                repo: None,
                level: None,
            },
            seen: None,
        });
        addresses.extend(others);
        let count = addresses.len();
        if count > MOST_ADDRESSES {
            let most = MOST_ADDRESSES;
            return Err(StatementRefused::TooMany { count, most });
        }
        Ok(Self {
            addresses,
            offered,
            commits: commits.clone(),
        })
    }

    pub(super) fn asked(&self) -> Vec<AddressAsked> {
        self.addresses.iter().map(|one| one.asked.clone()).collect()
    }

    /// The proofs of all of them, by the `answers` to [`Self::asked`]. `readable` are the repositories open to
    /// whoever checks, and `known` the addresses of the document that led somewhere
    /// once, with what each lacks when it leads nowhere.
    pub(super) fn proven(
        self,
        answers: Vec<AddressAnswer>,
        readable: &BTreeSet<RepoId>,
        known: &BTreeMap<AddressText, GoneReason>,
    ) -> Result<Vec<CheckedAddress>, StatementRefused> {
        let (mut proven, mut lacking) = (Vec::new(), Vec::new());
        for (at, (one, answer)) in self.addresses.into_iter().zip(answers).enumerate() {
            let written = one.asked.written.clone();
            let asked_in = one.asked.repo.iter().cloned().collect::<BTreeSet<_>>();
            if !asked_in.is_subset(readable) || !repos_of(&answer).is_subset(readable) {
                return Err(StatementRefused::RepositoryClosed { address: written });
            }
            let is_offered = at < self.offered;
            match settled(one, answer, &self.commits)? {
                Settled::Proven(address) => proven.push(address),
                Settled::Lacks(lack) => lacking.push((written, lack)),
                Settled::NoAddress => match known.get(&written) {
                    Some(reason) => lacking.push((written, Lack::Gone(*reason))),
                    None if is_offered => lacking.push((written, Lack::NotFound)),
                    // Nothing says that these words of the paragraph are an address.
                    None => {}
                },
                Settled::NoGraph => {
                    if is_offered || known.contains_key(&written) {
                        lacking.push((written, Lack::Unknown(DoubtReason::NoGraph)));
                    }
                }
            }
        }
        if !lacking.is_empty() {
            return Err(StatementRefused::EvidenceIncomplete { lacking });
        }
        if proven.is_empty() {
            return Err(StatementRefused::NoCode);
        }
        Ok(proven)
    }
}

/// What came of one address.
enum Settled {
    Proven(CheckedAddress),
    Lacks(Lack),
    NoAddress,
    NoGraph,
}

fn repos_of(answer: &AddressAnswer) -> BTreeSet<RepoId> {
    match answer {
        AddressAnswer::Found(FoundAddress { repo, .. })
        | AddressAnswer::Gone { repo, .. }
        | AddressAnswer::NoCall { repo } => [repo.clone()].into(),
        AddressAnswer::Apart { repos } => repos.iter().cloned().collect(),
        AddressAnswer::Unknown { repos, .. } => repos.clone(),
        AddressAnswer::Nothing => BTreeSet::new(),
    }
}

/// The proof of one address: that of the code graph, and that of the machine where the graph can have none.
fn settled(
    offered: OfferedAddress,
    answer: AddressAnswer,
    commits: &BTreeMap<RepoId, CommitSha>,
) -> Result<Settled, StatementRefused> {
    let OfferedAddress { asked, seen } = offered;
    let differs = || StatementRefused::EvidenceDiffers {
        address: asked.written.clone(),
    };
    let found = match answer {
        AddressAnswer::Found(found) => found,
        AddressAnswer::Apart { .. } => {
            return Err(invalid(&asked.written, AddressFault::Apart));
        }
        AddressAnswer::Unknown {
            reason: reason @ (DoubtReason::NoGraph | DoubtReason::NotInGraph),
            ..
        } => {
            let commit = asked.repo.as_ref().and_then(|repo| commits.get(repo));
            return Ok(match (seen, asked.repo.clone(), commit) {
                (Some(seen), Some(repo), Some(commit)) => {
                    let commit = commit.clone();
                    Settled::Proven(by_machine(asked, seen, repo, commit))
                }
                _ if reason == DoubtReason::NoGraph => Settled::NoGraph,
                _ => Settled::Lacks(Lack::Unknown(reason)),
            });
        }
        AddressAnswer::Unknown { reason, .. } => return Ok(Settled::Lacks(Lack::Unknown(reason))),
        AddressAnswer::Gone { .. } | AddressAnswer::NoCall { .. } | AddressAnswer::Nothing
            if seen.is_some() =>
        {
            return Err(differs());
        }
        AddressAnswer::Gone { reason, .. } => return Ok(Settled::Lacks(Lack::Gone(reason))),
        AddressAnswer::NoCall { .. } => return Ok(Settled::Lacks(Lack::NoCall)),
        AddressAnswer::Nothing => return Ok(Settled::NoAddress),
    };
    let FoundAddress {
        repo,
        commit,
        path,
        symbol,
        holds,
    } = found;
    match holds {
        Holds::Proof(proof) => {
            let other = seen.is_some_and(|seen| {
                let verdict = seen.proof.against(&CodeNow::There(proof.clone()));
                match verdict {
                    // Other rules on the machine are no other code.
                    AddressVerdict::Held | AddressVerdict::Uncertain(_) => false,
                    AddressVerdict::Changed(_) | AddressVerdict::Broken(_) => true,
                }
            });
            if other {
                return Err(differs());
            }
            Ok(Settled::Proven(CheckedAddress {
                written: asked.written,
                reaches: asked.reaches,
                repo,
                path,
                symbol,
                commit,
                proof,
                source: ProofSource::Server,
            }))
        }
        Holds::FileOnly(digest) => match seen {
            Some(seen) if seen.proof.files.as_ref() == Some(&digest) => {
                Ok(Settled::Proven(by_machine(asked, seen, repo, commit)))
            }
            Some(_) => Err(differs()),
            None => Ok(Settled::Lacks(Lack::Levels([CheckLevel::Exists].into()))),
        },
        Holds::NoSuchLevel(levels) => Ok(Settled::Lacks(Lack::Levels(levels))),
    }
}

fn by_machine(
    asked: AddressAsked,
    seen: SeenAddress,
    repo: RepoId,
    commit: CommitSha,
) -> CheckedAddress {
    CheckedAddress {
        written: asked.written,
        reaches: asked.reaches,
        repo,
        path: seen.path,
        symbol: seen.symbol,
        commit,
        proof: seen.proof,
        source: ProofSource::Machine,
    }
}

#[cfg(test)]
#[path = "evidence_tests.rs"]
mod tests;
