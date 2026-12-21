//! The guard's part in a pool of worktrees: a worktree a host wants and gives back, the signs of
//! life its holders leave while they work, the holds an agent's or a session's end lets go of, and
//! the check that nobody works in a pool worktree their session does not hold.
//!
//! A worktree wanted is answered whatever else stands: switched off, outside every governed
//! checkout, in a checkout that lends no worktrees, with the server out of reach, in a pool still
//! being prepared. Every one of those makes the worktree the host would have made itself, and says
//! why; only a pool whose every worktree stayed held for as long as the host's deadline leaves
//! before a reset refuses. A worktree given back is released when it is a pool worktree its session
//! holds, and never deleted; any other worktree given back is removed as git removes one, never by
//! force. A worktree given back is named, in every notice and to every port, in its ordinary
//! spelling, whatever spelling the host gave.
//!
//! An agent's end releases its hold on the server but leaves its worktree in use on this machine
//! for as long as an agent's silence: a host may continue an agent after it ended, in the same
//! worktree, and no other holder is handed that worktree meanwhile. The end of its session lets go
//! of every worktree its agents left so, at once. Only a tool call that goes ahead is a sign of
//! life, and a tool run counts only in a worktree the one who ran it may work in: a refused call,
//! or a reader in somebody else's worktree, keeps nobody's hold alive. A worktree nobody holds is
//! taken again for the one working in it only once their call is judged and let through.

use std::path::{Path, PathBuf};

use yw_domain::slot::split_commands;
use yw_domain::worktree::WorktreeName;

use crate::adapter::{HostAdapter, WorktreeTerms};
use crate::event::{AgentKey, HostEvent, ToolCall, WorktreeLabel};
use crate::outcome::GuardOutcome;
use crate::ports::{
    Afterwards, Removal, Retaken, SessionRef, WorktreeHolder, WorktreePool, WorktreeRecord,
    WorktreeTake,
};
use crate::text::Text;
use crate::wording;

use super::{Guard, Problem, Run};

pub(super) const RUN_HOLD_LOST: &str = "The active run's driver no longer holds this worktree.";

impl Guard<'_> {
    /// The answer to a worktree wanted or given back, which the guard gives switched off or not
    /// and whether or not a checkout governs the event's directory; `None` for every other event.
    pub(super) fn worktree_event(
        &self,
        adapter: &dyn HostAdapter,
        event: &HostEvent,
        switched_off: bool,
    ) -> Option<GuardOutcome> {
        let session = || SessionRef {
            host: adapter.id(),
            key: event.session_key().clone(),
        };
        match event {
            HostEvent::WorktreeWanted {
                cwd, label, agent, ..
            } => {
                let holder = WorktreeHolder {
                    session: session(),
                    agent: agent.clone(),
                };
                Some(self.wanted(adapter, &holder, cwd, label, switched_off))
            }
            HostEvent::WorktreeReturned { cwd, path, .. } => {
                Some(self.returned(adapter, &session(), cwd, path, switched_off))
            }
            HostEvent::SessionStarted { .. }
            | HostEvent::BeforeTool { .. }
            | HostEvent::AfterTool { .. }
            | HostEvent::PromptSubmitted { .. }
            | HostEvent::Stopped { .. }
            | HostEvent::AgentEnded { .. }
            | HostEvent::SessionEnded { .. } => None,
        }
    }

    /// A worktree from the pool for `holder`; the host's own worktree when the pool cannot serve
    /// one; a refusal when every worktree of the pool stayed held. Nothing for a host that does not
    /// serve worktrees.
    fn wanted(
        &self,
        adapter: &dyn HostAdapter,
        holder: &WorktreeHolder,
        cwd: &Path,
        label: &WorktreeLabel,
        switched_off: bool,
    ) -> GuardOutcome {
        let Some(terms) = served(adapter) else {
            return GuardOutcome::silent();
        };
        let unserved = if switched_off {
            Unserved::because(wording::WORKTREE_SWITCHED_OFF)
        } else {
            match self.pool_answer(cwd, holder, &terms) {
                Ok(outcome) => return outcome,
                Err(unserved) => unserved,
            }
        };
        match self.workspaces.git().make_worktree(cwd, &terms.own, label) {
            Ok(path) => GuardOutcome::Worktree {
                path,
                notice: Some(Text::new(unserved.notice)),
            },
            Err(failure) => GuardOutcome::NoWorktree {
                reason: Text::new(wording::no_own_worktree(&unserved.reason, &failure)),
            },
        }
    }

    /// The pool's answer for `holder`, or why the pool cannot serve one.
    fn pool_answer(
        &self,
        cwd: &Path,
        holder: &WorktreeHolder,
        terms: &WorktreeTerms,
    ) -> Result<GuardOutcome, Unserved> {
        let workspace = match self.workspaces.open(cwd) {
            Ok(Some(workspace)) => workspace,
            Ok(None) => return Err(Unserved::because(wording::WORKTREE_UNGOVERNED)),
            Err(error) => return Err(Unserved::because(&error.to_string())),
        };
        let Some(pool) = workspace.worktree_pool() else {
            let reason = workspace.worktree_pool_refused();
            return Err(Unserved::because(
                reason.as_deref().unwrap_or(wording::WORKTREE_NO_POOL),
            ));
        };
        match pool.take(holder, terms.deadline()) {
            WorktreeTake::Took { path, notes, .. } => Ok(GuardOutcome::Worktree {
                path,
                notice: wording::took_worktree(&notes).map(Text::new),
            }),
            WorktreeTake::Busy(busy) => Ok(GuardOutcome::NoWorktree {
                reason: Text::new(wording::worktrees_busy(&busy)),
            }),
            WorktreeTake::Preparing(preparing) => Err(Unserved {
                reason: wording::WORKTREE_PREPARING.to_owned(),
                notice: wording::own_worktree_while_preparing(&preparing),
            }),
            WorktreeTake::CannotServe(reason) => Err(Unserved::because(&reason)),
        }
    }

    /// A worktree the host is done with: a pool worktree is released when `session` holds it and
    /// kept on disk whatever happens; any other worktree is removed as git removes one. Nothing for
    /// a host that does not serve worktrees, and nothing that needs the server while switched off.
    fn returned(
        &self,
        adapter: &dyn HostAdapter,
        session: &SessionRef,
        cwd: &Path,
        path: &Path,
        switched_off: bool,
    ) -> GuardOutcome {
        if served(adapter).is_none() {
            return GuardOutcome::silent();
        }
        let path = self.workspaces.git().plain(&cwd.join(path));
        for place in [path.as_path(), cwd] {
            let Ok(Some(workspace)) = self.workspaces.open(place) else {
                continue;
            };
            let Some(pool) = workspace.worktree_pool() else {
                continue;
            };
            let Some(name) = pool.worktree_at(cwd, &path) else {
                continue;
            };
            if switched_off {
                return GuardOutcome::silent();
            }
            return release_returned(pool, session, &name);
        }
        match self.workspaces.git().remove_worktree(&path) {
            Removal::Removed | Removal::Absent => GuardOutcome::silent(),
            Removal::Kept(why) => GuardOutcome::notice(wording::worktree_kept(&path, &why)),
            Removal::Pooled => GuardOutcome::notice(wording::pool_worktree_kept(&path)),
        }
    }
}

/// Why the pool did not serve a wanted worktree, and the notice of the host's own worktree made
/// in its place.
struct Unserved {
    /// The reason, to sit inside another sentence.
    reason: String,
    /// The notice of the host's own worktree.
    notice: String,
}

impl Unserved {
    /// The pool did not serve for `reason`, and the notice says so.
    fn because(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
            notice: wording::own_worktree(reason),
        }
    }
}

/// Releases the hold `session` or one of its agents has on the pool worktree `name` given back;
/// leaves another holder's hold alone.
fn release_returned(
    pool: &dyn WorktreePool,
    session: &SessionRef,
    name: &WorktreeName,
) -> GuardOutcome {
    let held = pool
        .records(session)
        .iter()
        .any(|record| record.this_session && record.worktree == *name);
    if !held {
        return GuardOutcome::silent();
    }
    match pool.release(name, Afterwards::Free) {
        Ok(()) => GuardOutcome::silent(),
        Err(error) => {
            GuardOutcome::notice(wording::worktree_not_released(name, &error.to_string()))
        }
    }
}

/// The terms of a host that serves worktrees; `None` for any other.
fn served(adapter: &dyn HostAdapter) -> Option<WorktreeTerms> {
    adapter
        .worktree_terms()
        .filter(|_| adapter.capabilities().serves_worktrees)
}

/// Where a pool worktree's hold stands for an event of a session or of one of its agents.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Standing<'a> {
    /// No hold of it is recorded on this machine.
    Free,
    /// The one asking holds it, or works where its session lets it: the session's agents work in
    /// the session's own tree, and the session may look into its agents' trees.
    Held,
    /// Another agent of the same session holds it, and the one asking is an agent too: an agent
    /// that ended and was continued finds the worktree it left handed to a sibling.
    Sibling(&'a WorktreeRecord),
    /// Another session, or an agent of one, holds it.
    Other(&'a WorktreeRecord),
}

/// Where the hold of a worktree whose record is `record` stands for the session the record was
/// read for, asking as its agent `agent` or as itself.
pub(super) fn standing<'a>(
    record: Option<&'a WorktreeRecord>,
    agent: Option<&AgentKey>,
) -> Standing<'a> {
    match record {
        None => Standing::Free,
        Some(record) if !record.this_session => Standing::Other(record),
        Some(record) => match (agent, record.agent.as_ref()) {
            (Some(asking), Some(holding)) if asking != holding => Standing::Sibling(record),
            _ => Standing::Held,
        },
    }
}

/// Where a session or its agent stands on the pool worktree it works in.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Holding {
    /// It may go on: it works in no pool worktree, or in one it may work in.
    Go,
    /// Another holder has the worktree; the sentence says who.
    Refused(String),
    /// Nobody holds the worktree, which it may take again once its call goes ahead.
    Free(WorktreeName),
}

/// A recorded holder as a refusal names it.
fn shown(record: &WorktreeRecord) -> wording::WorktreeHolderShown<'_> {
    wording::WorktreeHolderShown {
        agent: record.agent.as_ref(),
        purpose: record.purpose.as_ref(),
        since: Some(record.since),
    }
}

/// The directories a command line works in by name: those it changes to (`cd`, `pushd`) and those
/// it runs git in (`git -C <dir>`, `git --work-tree <dir>`), in the order written.
pub(super) fn dirs_named(command: &str) -> Vec<String> {
    let mut dirs = Vec::new();
    for simple in split_commands(command) {
        let mut words = simple.words.iter().map(String::as_str);
        match words.next().map(program_name) {
            Some("cd" | "pushd") => {
                if let Some(dir) = words.find(|word| !word.starts_with('-') || *word == "-")
                    && dir != "-"
                {
                    dirs.push(dir.to_owned());
                }
            }
            Some("git") => git_dirs(words, &mut dirs),
            _ => {}
        }
    }
    dirs
}

/// The directories named by git's options before its subcommand.
fn git_dirs<'w>(mut words: impl Iterator<Item = &'w str>, dirs: &mut Vec<String>) {
    while let Some(word) = words.next() {
        match word {
            "-C" | "--work-tree" => {
                if let Some(dir) = words.next() {
                    dirs.push(dir.to_owned());
                }
            }
            "-c" | "--git-dir" | "--namespace" | "--config-env" => {
                words.next();
            }
            option if option.starts_with("--work-tree=") => {
                dirs.push(option["--work-tree=".len()..].to_owned());
            }
            option if option.starts_with('-') => {}
            _ => return,
        }
    }
}

fn program_name(word: &str) -> &str {
    word.rsplit(['/', '\\']).next().unwrap_or(word)
}

pub(super) fn tool_paths(call: &ToolCall) -> Vec<PathBuf> {
    match call {
        ToolCall::Edit { paths } => paths.clone(),
        ToolCall::Shell { command } => dirs_named(command).into_iter().map(PathBuf::from).collect(),
        ToolCall::Other => Vec::new(),
    }
}

impl Run<'_> {
    /// The pool of the checkout this run is in, and the worktree of it `path` lies in.
    fn pool_worktree(&self, cwd: &Path, path: &Path) -> Option<(&dyn WorktreePool, WorktreeName)> {
        let pool = self.workspace.worktree_pool()?;
        let name = pool.worktree_at(cwd, path)?;
        Some((pool, name))
    }

    /// Leaves a sign of life in the pool worktree `cwd` lies in, when the session or its `agent`
    /// may work in it by this machine's records: its holder, or the session looking into its
    /// agent's tree. Nothing for anyone else, nor in a worktree nobody holds.
    pub(super) fn leave_holders_beat(&self, cwd: &Path, agent: Option<&AgentKey>) {
        let Some((pool, name)) = self.pool_worktree(cwd, cwd) else {
            return;
        };
        let records = pool.records(&self.session);
        let record = records.iter().find(|record| record.worktree == name);
        if standing(record, agent) == Standing::Held {
            pool.touch(&name, &self.session, agent, self.now);
        }
    }

    /// Leaves a sign of life in each pool worktree a tool about to run works in by name: the files
    /// an edit writes, the directories a command line changes to or runs git in. Left only for a
    /// call the guard lets through.
    pub(super) fn leave_beats(&self, cwd: &Path, paths: &[PathBuf], agent: Option<&AgentKey>) {
        let mut touched: Vec<WorktreeName> = Vec::new();
        for path in paths {
            if let Some((pool, name)) = self.pool_worktree(cwd, path)
                && !touched.contains(&name)
            {
                pool.touch(&name, &self.session, agent, self.now);
                touched.push(name);
            }
        }
    }

    /// Where the session or its `agent` stands on the pool worktree `cwd` lies in, by this
    /// machine's records alone: free to go on, refused because another holder has it, or in a
    /// worktree nobody holds, which they may take again.
    pub(super) fn holding(&self, cwd: &Path, agent: Option<&AgentKey>) -> Holding {
        let Some((pool, name)) = self.pool_worktree(cwd, cwd) else {
            return Holding::Go;
        };
        let records = pool.records(&self.session);
        let record = records.iter().find(|record| record.worktree == name);
        match standing(record, agent) {
            Standing::Held => Holding::Go,
            Standing::Sibling(record) => Holding::Refused(wording::held_by_a_sibling(
                &name,
                &shown(record),
                pool.rescued(&name).as_deref(),
            )),
            Standing::Other(record) => Holding::Refused(wording::not_the_holder(
                &name,
                &shown(record),
                pool.rescued(&name).as_deref(),
            )),
            Standing::Free => Holding::Free(name),
        }
    }

    /// Takes the worktree `name` nobody holds again for the session or its `agent`, as it is: they
    /// were at work in it already. The refusal when another holder took it in the meantime, or the
    /// holder holds another; `None` when they may go on, also when the server could not say.
    pub(super) fn retake(&self, name: &WorktreeName, agent: Option<&AgentKey>) -> Option<String> {
        if self.workspace.managed_run() {
            return Some(RUN_HOLD_LOST.to_owned());
        }
        let pool = self.workspace.worktree_pool()?;
        let holder = WorktreeHolder {
            session: self.session.clone(),
            agent: agent.cloned(),
        };
        match pool.retake(name, &holder) {
            Ok(Retaken::Took) | Err(_) => None,
            Ok(Retaken::HoldsAnother { worktree }) => {
                Some(wording::holds_another(name, &worktree, agent.is_some()))
            }
            Ok(Retaken::Held { agent, purpose }) => {
                let holder = wording::WorktreeHolderShown {
                    agent: agent.as_ref(),
                    purpose: purpose.as_ref(),
                    since: None,
                };
                Some(wording::not_the_holder(
                    name,
                    &holder,
                    pool.rescued(name).as_deref(),
                ))
            }
        }
    }

    /// The refusal for a session or `agent` of it working in a pool worktree, `cwd`, that they
    /// hold no hold on and another holder has. A worktree nobody holds is taken again for them, as
    /// it is. `None` when they may go on, also when the server could not say.
    pub(super) fn not_the_holder(&self, cwd: &Path, agent: Option<&AgentKey>) -> Option<String> {
        match self.holding(cwd, agent) {
            Holding::Go => None,
            Holding::Refused(refusal) => Some(refusal),
            Holding::Free(name) => self.retake(&name, agent),
        }
    }

    /// Releases the holds of the agent that ended, when this machine records one: an agent that
    /// held nothing costs no call. Its worktree stays in use on this machine while its last sign of
    /// life is younger than an agent's silence, as the host may continue the agent in it.
    pub(super) fn agent_ended(&self, agent: &AgentKey) -> GuardOutcome {
        let Some(pool) = self.workspace.worktree_pool() else {
            return GuardOutcome::silent();
        };
        let held: Vec<WorktreeName> = pool
            .records(&self.session)
            .into_iter()
            .filter(|record| record.this_session && record.agent.as_ref() == Some(agent))
            .map(|record| record.worktree)
            .collect();
        for name in held {
            if let Err(error) = pool.release(&name, Afterwards::InUse) {
                return self.no_decision(Problem::from(error));
            }
        }
        GuardOutcome::silent()
    }

    /// Lets go of the worktrees the session's ended agents left in use on this machine, and ends
    /// the session on the server whatever it held, so it no longer counts as at work and its holds
    /// and its agents' are freed; this machine then forgets its records of those holds. A session
    /// ends once, so the end is tried even when the server could not be reached a moment ago; a
    /// server that cannot be reached is a notice, and the records stay.
    pub(super) fn session_ended(&self) -> GuardOutcome {
        let pool = self.workspace.worktree_pool();
        if let Some(pool) = pool {
            pool.free_left(&self.session);
        }
        match self.call_through(|gateway| gateway.end_session(&self.session)) {
            Ok(()) => {
                if let Some(pool) = pool {
                    pool.forget_session(&self.session);
                }
                GuardOutcome::silent()
            }
            Err(problem) => self.no_decision(problem),
        }
    }
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;

    use super::*;

    fn record(this_session: bool, agent: Option<&str>) -> WorktreeRecord {
        WorktreeRecord {
            worktree: WorktreeName::parse("worktree2").unwrap(),
            this_session,
            agent: agent.map(|agent| AgentKey::parse(agent).unwrap()),
            purpose: None,
            since: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn a_worktree_is_free_without_a_record_held_by_its_session_and_else_anothers() {
        let a1 = AgentKey::parse("a1").unwrap();
        assert_eq!(standing(None, None), Standing::Free);
        let ours = record(true, None);
        assert_eq!(standing(Some(&ours), None), Standing::Held);
        assert_eq!(
            standing(Some(&ours), Some(&a1)),
            Standing::Held,
            "an agent works in its session's tree"
        );
        let theirs = record(false, None);
        assert_eq!(standing(Some(&theirs), None), Standing::Other(&theirs));
        assert_eq!(standing(Some(&theirs), Some(&a1)), Standing::Other(&theirs));
    }

    #[test]
    fn an_agent_in_a_tree_another_agent_of_its_session_holds_is_not_its_holder() {
        let a1 = AgentKey::parse("a1").unwrap();
        let b2 = AgentKey::parse("b2").unwrap();
        let its_own = record(true, Some("a1"));
        assert_eq!(standing(Some(&its_own), Some(&a1)), Standing::Held);
        let siblings = record(true, Some("b2"));
        assert_eq!(
            standing(Some(&siblings), Some(&a1)),
            Standing::Sibling(&siblings)
        );
        assert_eq!(
            standing(Some(&siblings), None),
            Standing::Held,
            "the session may look into its agents' trees"
        );
        assert_eq!(standing(Some(&siblings), Some(&b2)), Standing::Held);
    }

    #[test]
    fn a_command_line_names_the_directories_it_changes_to_and_runs_git_in() {
        assert_eq!(
            dirs_named("cd ../w2 && git -C /pool/w3 -c a=b status; git --work-tree=/pool/w4 log"),
            ["../w2", "/pool/w3", "/pool/w4"]
        );
        assert_eq!(
            dirs_named("git -c core.x=y --work-tree /pool/w5 commit -C HEAD"),
            ["/pool/w5"],
            "an option of the subcommand is not git's"
        );
        assert_eq!(dirs_named("cd -P /pool/w6"), ["/pool/w6"]);
        assert!(dirs_named("cd - && ls /pool/w7 && /usr/bin/git status").is_empty());
        assert_eq!(dirs_named("/usr/bin/git -C w8 diff"), ["w8"]);
    }
}
