//! Sending the signs of life this machine's holders left in the worktrees of its pools.
//!
//! The server ends a hold whose holder stays silent too long, and a holder working in a worktree
//! leaves only a beat file behind: whatever notices the work changes the file, without the network.
//! A sending reads, in every pool of the project on this machine, each worktree this machine holds
//! a record of whose beat file changed since the last sending and since the record's take, and
//! sends one beat per such worktree, for the holder the record names, dated by the file's change.
//! Each beat names the branch its worktree is on, and the pool's beats the repository its
//! worktrees are of, as the pool's record says where they live and which repository the lending
//! checkout names; a pool with no record sends no repository and no branch.
//!
//! A beat the server answers as kept names the work item its hold is for; an item other than the
//! one the record names was learned from an edit, and the record learns it too. A beat the server
//! answers as unknown names a hold the server ended while the beats could not reach it. The
//! worktree is then taken again, by its name alone, for the same holder, the same purpose and the
//! item the record names — as learned when the hold had learned it, so a later edit may still
//! replace it; when another holder has it by then, this machine forgets its record of the earlier
//! holder and touches nothing else.
//!
//! A server without the worktree routes is older than this client: the signs of life are dropped
//! without a word, and that server is not asked again for a day — unless a take, a release or a
//! listing of worktrees is answered after it was found so, which shows the server serves them now.
//! Every sending that ends, with beats or without, is remembered as the last one, so the same signs
//! of life are not sent twice.

use std::path::Path;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use yw_agent_host::upkeep::is_fresh;
use yw_client::api::{
    BeatWorktreesRequest, BeatenWorktree, TakeWorktreeRequest, WorktreeBeat, WorktreeOutcome,
};
use yw_client::branch::top_branch;
use yw_client::state::{StateDir, WorktreeHoldRecord, WorktreeState, read_json, write_json};
use yw_client::{Client, ClientError};
use yw_domain::ids::SessionId;
use yw_domain::radar::BranchName;
use yw_domain::report::MachineId;
use yw_domain::slot::Purpose;
use yw_domain::worktree::{PoolId, WorktreeName};

use crate::commands::worktree::DEFAULT_PURPOSE;
use crate::commands::worktree::holders::Holders;

/// How long a server found to serve no worktree pools is not asked again.
pub const UNSERVED_FOR: Duration = Duration::days(1);

/// The file of the project's cache that says when the server last answered a worktree route.
const SERVED: &str = "worktrees-served";

#[derive(Serialize, Deserialize)]
struct Served {
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
}

/// Remembers that the server answered a worktree route at `at`, when it had been found before then
/// to serve no worktree pools: from now on the signs of life are sent again.
pub fn served(state: &StateDir, at: OffsetDateTime) {
    let Some(unserved) = state.worktrees_unserved_at() else {
        return;
    };
    if served_at(state).is_some_and(|served| served >= unserved) {
        return;
    }
    if let Err(error) = write_json(&state.json_file(SERVED), &Served { at }) {
        tracing::debug!(error = %error, "a server serving worktree pools could not be remembered");
    }
}

/// When the server last answered a worktree route, as far as this machine remembers.
fn served_at(state: &StateDir) -> Option<OffsetDateTime> {
    read_json::<Served>(&state.json_file(SERVED)).map(|served| served.at)
}

/// Whether the server was found, within a day of `now` and since it last answered a worktree
/// route, to serve no worktree pools.
pub fn unserved(state: &StateDir, now: OffsetDateTime) -> bool {
    let Some(unserved) = state.worktrees_unserved_at() else {
        return false;
    };
    is_fresh(unserved, now, UNSERVED_FOR) && served_at(state).is_none_or(|served| served < unserved)
}

/// What a sending did.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct Sent {
    /// How many signs of life reached the server.
    pub beats: usize,
    /// The worktrees taken again for the holder their record names, the server having let them go.
    pub retaken: Vec<WorktreeName>,
    /// The worktrees whose record this machine forgot, another holder having them now.
    pub forgotten: Vec<WorktreeName>,
    /// Whether the server serves no worktree pools, so that nothing was sent.
    pub unserved: bool,
}

/// What a sending works with.
pub struct Beats<'a> {
    /// The server.
    pub client: &'a Client,
    /// What this machine remembers of the project.
    pub state: &'a StateDir,
    /// The member's session the beats are sent from.
    pub sender: SessionId,
    /// This machine.
    pub machine: &'a MachineId,
    /// The state directory of the client.
    pub state_base: &'a Path,
    /// Who is told what was learned under a hold that is over and could not be deleted.
    pub tell: &'a (dyn Fn(&str) + Sync),
}

impl Beats<'_> {
    /// Sends the signs of life left since the last sending, as of `now`.
    ///
    /// # Errors
    /// The [`ClientError`] of a server that gave no decision; the signs of life are then left to
    /// the next sending. A refusal of one pool's beats is logged and the other pools are sent.
    pub async fn send(&self, now: OffsetDateTime) -> Result<Sent, ClientError> {
        let mut sent = Sent::default();
        if unserved(self.state, now) {
            sent.unserved = true;
            self.remember_sent(now);
            return Ok(sent);
        }
        let since = self.state.worktree_beats_sent_at();
        for (pool, files) in self.state.worktree_pools() {
            let recorded = files.pool();
            let branch_of = |name: &WorktreeName| {
                let recorded = recorded.as_ref()?;
                top_branch(&recorded.root.join(name.as_str()))
            };
            let beats = due(&files.holds(), |name| files.beat_at(name), branch_of, since);
            if beats.is_empty() {
                continue;
            }
            let count = beats.len();
            let request = BeatWorktreesRequest {
                session_id: self.sender,
                machine: self.machine.clone(),
                pool: pool.clone(),
                repo: recorded.map(|recorded| recorded.repo),
                beats,
            };
            let answer = match self.client.beat_worktrees(&request).await {
                Ok(answer) => answer,
                Err(ClientError::ServerTooOld { .. }) => {
                    if let Err(error) = self.state.remember_worktrees_unserved(now) {
                        tracing::debug!(error = %error, "a server without worktree pools could not be remembered");
                    }
                    sent.unserved = true;
                    self.remember_sent(now);
                    return Ok(sent);
                }
                Err(error) if error.is_unavailable() => return Err(error),
                Err(error) => {
                    tracing::debug!(
                        code = error.code(),
                        "the signs of life of a pool were refused"
                    );
                    continue;
                }
            };
            sent.beats += count;
            for kept in &answer.kept {
                self.learn_item(&files, kept);
            }
            for unknown in &answer.unknown {
                self.take_again(&pool, &files, unknown, &mut sent).await?;
            }
        }
        self.remember_sent(now);
        Ok(sent)
    }

    /// Takes the worktree a beat named in vain again for the holder this machine's record names;
    /// forgets the record when another holder has the worktree.
    async fn take_again(
        &self,
        pool: &PoolId,
        files: &WorktreeState,
        unknown: &BeatenWorktree,
        sent: &mut Sent,
    ) -> Result<(), ClientError> {
        let name = &unknown.worktree;
        let is_holder = |record: &WorktreeHoldRecord| {
            !record.managed_run && record.is_of(unknown.holder_session, unknown.agent.as_ref())
        };
        let Some(record) = files.hold(name).filter(is_holder) else {
            return Ok(());
        };
        let Some(purpose) = record
            .purpose
            .clone()
            .or_else(|| Purpose::parse(DEFAULT_PURPOSE).ok())
        else {
            return Ok(());
        };
        let (item, learned_item) = record.retaken_item();
        let request = TakeWorktreeRequest {
            session_id: record.session_id,
            machine: self.machine.clone(),
            pool: pool.clone(),
            names: vec![name.clone()],
            agent: record.agent.clone(),
            purpose,
            item,
            learned_item,
        };
        match self.client.take_worktree(&request).await {
            Ok(took)
                if took.outcome == WorktreeOutcome::Took
                    && took.worktree.as_ref() == Some(name) =>
            {
                sent.retaken.push(name.clone());
            }
            Ok(_) => {
                if files.hold(name).is_some_and(|record| is_holder(&record)) {
                    let root = files.pool().map(|pool| pool.root);
                    if let Err(error) = self.holders(files, root.as_deref()).forget(name) {
                        tracing::debug!(error = %error, "a worktree's holder could not be forgotten");
                    }
                    sent.forgotten.push(name.clone());
                }
            }
            Err(error) if error.is_unavailable() => return Err(error),
            Err(error) => {
                tracing::debug!(
                    code = error.code(),
                    "a worktree the server let go of could not be taken again"
                );
            }
        }
        Ok(())
    }

    fn remember_sent(&self, at: OffsetDateTime) {
        if let Err(error) = self.state.remember_worktree_beats_sent(at) {
            tracing::debug!(error = %error, "the sending of signs of life could not be remembered");
        }
    }

    /// Writes the item the server says a kept hold is for into this machine's record of that hold,
    /// when the record names the kept hold's holder and the item changes it.
    fn learn_item(&self, files: &WorktreeState, kept: &BeatenWorktree) {
        let Some(record) = files
            .hold(&kept.worktree)
            .filter(|record| record.is_of(kept.holder_session, kept.agent.as_ref()))
        else {
            return;
        };
        let Some(learned) = record.answered(kept.item) else {
            return;
        };
        let root = files.pool().map(|pool| pool.root);
        let holders = self.holders(files, root.as_deref());
        if let Err(error) = holders.remember(&kept.worktree, &learned) {
            tracing::debug!(error = %error, "the item a worktree's hold learned could not be recorded");
        }
    }

    fn holders<'h>(&'h self, files: &'h WorktreeState, root: Option<&'h Path>) -> Holders<'h> {
        Holders {
            files,
            root,
            state_base: self.state_base,
            tell: self.tell,
        }
    }
}

/// The beats due for the holds this machine records in one pool: one for each worktree whose
/// sign of life, read by `beat_at`, is newer than the last sending `since` and no older than the
/// record's take, for the holder the record names, with the branch `branch_of` reads the worktree
/// is on. The branch is read only for a beat that is due.
pub fn due(
    holds: &[(WorktreeName, WorktreeHoldRecord)],
    beat_at: impl Fn(&WorktreeName) -> Option<OffsetDateTime>,
    branch_of: impl Fn(&WorktreeName) -> Option<BranchName>,
    since: Option<OffsetDateTime>,
) -> Vec<WorktreeBeat> {
    holds
        .iter()
        .filter(|(_, record)| !record.managed_run)
        .filter_map(|(name, record)| {
            let seen_at = beat_at(name)?;
            let new = since.is_none_or(|since| seen_at > since);
            (new && seen_at >= record.taken_at).then(|| WorktreeBeat {
                worktree: name.clone(),
                holder_session: record.session_id,
                agent: record.agent.clone(),
                seen_at,
                branch: branch_of(name),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use yw_domain::worktree::AgentKey;

    use super::*;

    fn name(text: &str) -> WorktreeName {
        WorktreeName::parse(text).unwrap()
    }

    fn no_branch(_: &WorktreeName) -> Option<BranchName> {
        None
    }

    fn at(minutes: i64) -> OffsetDateTime {
        OffsetDateTime::UNIX_EPOCH + Duration::days(20_000) + Duration::minutes(minutes)
    }

    fn record(session: u64, agent: Option<&str>, taken_at: OffsetDateTime) -> WorktreeHoldRecord {
        WorktreeHoldRecord {
            session_id: SessionId(session),
            agent: agent.map(|agent| AgentKey::parse(agent).unwrap()),
            purpose: None,
            item: None,
            item_learned: false,
            managed_run: false,
            taken_at,
            reset_done: true,
            code_key: None,
        }
    }

    #[test]
    fn a_beat_is_sent_for_the_recorded_holder_once_per_new_sign_of_life() {
        let holds = vec![
            (name("worktree1"), record(4, Some("a1"), at(0))),
            (name("worktree2"), record(4, None, at(0))),
            (name("worktree3"), record(5, Some("b2"), at(0))),
        ];
        let beats = |worktree: &WorktreeName| match worktree.as_str() {
            "worktree1" => Some(at(12)),
            "worktree2" => Some(at(8)),
            _ => None,
        };
        let sent = due(&holds, beats, no_branch, Some(at(10)));
        assert_eq!(
            sent,
            vec![WorktreeBeat {
                worktree: name("worktree1"),
                holder_session: SessionId(4),
                agent: Some(AgentKey::parse("a1").unwrap()),
                seen_at: at(12),
                branch: None,
            }],
            "only what changed since the last sending, and only where a beat was left"
        );
        let never_sent = due(&holds, beats, no_branch, None);
        assert_eq!(never_sent.len(), 2);
        assert_eq!(never_sent[1].agent, None, "a session holds worktree2");
        assert!(due(&holds, beats, no_branch, Some(at(12))).is_empty());
    }

    #[test]
    fn a_sign_of_life_older_than_the_take_is_not_the_holders() {
        let holds = vec![(name("worktree1"), record(4, Some("a1"), at(30)))];
        assert!(due(&holds, |_| Some(at(20)), no_branch, None).is_empty());
        assert_eq!(due(&holds, |_| Some(at(30)), no_branch, None).len(), 1);
    }

    #[test]
    fn a_beat_carries_the_branch_its_worktree_is_on_and_none_where_none_is_read() {
        let holds = vec![
            (name("worktree1"), record(4, Some("a1"), at(0))),
            (name("worktree2"), record(4, Some("b2"), at(0))),
            (name("worktree3"), record(4, Some("c3"), at(0))),
        ];
        let asked = std::cell::RefCell::new(Vec::new());
        let branch_of = |worktree: &WorktreeName| {
            asked.borrow_mut().push(worktree.to_string());
            match worktree.as_str() {
                "worktree1" => BranchName::parse("alice/7-totals").ok(),
                _ => None,
            }
        };
        let beats = |worktree: &WorktreeName| match worktree.as_str() {
            "worktree3" => None,
            _ => Some(at(5)),
        };
        let sent = due(&holds, beats, branch_of, None);
        let branches: Vec<(String, Option<String>)> = sent
            .iter()
            .map(|beat| {
                let branch = beat.branch.as_ref().map(ToString::to_string);
                (beat.worktree.to_string(), branch)
            })
            .collect();
        assert_eq!(
            branches,
            [
                ("worktree1".to_owned(), Some("alice/7-totals".to_owned())),
                ("worktree2".to_owned(), None),
            ],
            "a detached head, or a worktree whose branch cannot be read, sends the beat alone"
        );
        assert_eq!(
            asked.into_inner(),
            ["worktree1", "worktree2"],
            "the branch is read only for a beat that is due"
        );
    }
}
