//! The worktrees of the checkout's pool, as the tools take them, give them back and list them, and
//! which of them the tools of a session may give back.

use std::sync::{Mutex, PoisonError};

use yw_client::Client;
use yw_client::api::{WorktreeRelease, WorktreeReleased};
use yw_client::state::WorktreeHoldRecord;
use yw_domain::ids::SessionId;
use yw_domain::report::MachineId;
use yw_domain::worktree::WorktreeName;

use super::Link;
use crate::commands::run::unfinished_copies::UnfinishedCopies;
use crate::commands::worktree::pool::Pool;
use crate::commands::worktree::project::ShellCommands;
use crate::commands::worktree::rescue::Author;
use crate::commands::worktree::take::{Ask, TakeError, Taken, TakenWorktree, Taker};
use crate::commands::worktree::{self, Listing, RandomIds};
use crate::failure::Failure;
use crate::guard::SystemClock;
use crate::mcp::inputs::{Releasing, WorktreeReleaseInput, WorktreeTakeInput};

/// How often a waiting worktree take asks again.
const WORKTREE_POLL: std::time::Duration = std::time::Duration::from_secs(5);

/// A worktree taken for an agent of the tool server's session: the worktree made ready, and what
/// the take did along the way.
#[derive(Debug, serde::Serialize)]
pub struct WorktreeTaken {
    /// The worktree, its path, its holder and what was done to it.
    #[serde(flatten)]
    pub taken: TakenWorktree,
    /// What the take said while it ran: work rescued onto a branch, a preparation that was
    /// started.
    pub notes: Vec<String>,
}

/// A worktree given back, and what the release did along the way.
#[derive(Debug, serde::Serialize)]
pub struct WorktreeGivenBack {
    /// The hold that ended.
    #[serde(flatten)]
    pub released: WorktreeReleased,
    /// What of the ended hold could not be deleted on this machine.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl Link {
    /// Takes a worktree of the checkout's pool for a fresh agent of this session, rescues the
    /// work it held, resets it (or prepares it), and answers it with the agent key; with a wait,
    /// asks again every 5 seconds until one is released or the wait is over. The take runs on a
    /// thread of its own, as the project's commands it waits for may run for minutes.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a directory whose checkout lends no worktrees, every
    /// worktree held past the wait, a worktree that would not become ready, or of the call.
    pub async fn worktree_take(&self, input: WorktreeTakeInput) -> Result<WorktreeTaken, Failure> {
        let purpose = input.purpose()?;
        let wait = input.wait()?;
        let item = match &input.item {
            Some(key) => Some(self.resolve(&key.key("item")?).await?),
            None => None,
        };
        let pool = self.pool()?;
        let machine = worktree::machine(&self.locations)?;
        let ask = Ask {
            session: self.session,
            agent: Some(worktree::minted(&RandomIds)?),
            purpose,
            item,
            wait,
            deadline: None,
            poll_every: WORKTREE_POLL,
        };
        let client = self.connection.client.clone();
        let author = Author::of(&self.connection.me.member);
        let (taken, notes) = tokio::task::spawn_blocking(move || {
            take_on_a_thread(&client, &pool, machine, author, &ask)
        })
        .await
        .map_err(|_| Failure::config("worktree_take", "The worktree take did not finish."))??;
        let taken = worktree::took(&self.connection, taken)?;
        Ok(WorktreeTaken { taken, notes })
    }

    /// Releases a worktree the caller holds, by its name or by the agent key its take answered. By
    /// name, only a worktree this machine records as taken for this session or one of its agents
    /// is let go of: whoever else holds it may be working in it, and the next take would rescue
    /// and reset the tree under them.
    ///
    /// # Errors
    /// A [`Failure`] for an invalid input, a worktree that neither the pool has nor this machine
    /// records as taken, one this session did not take, or of the call.
    pub async fn worktree_release(
        &self,
        input: WorktreeReleaseInput,
    ) -> Result<WorktreeGivenBack, Failure> {
        let releasing = input.releasing()?;
        let pool = self.pool()?;
        let release = match releasing {
            Releasing::Worktree(name) => {
                let record = pool.files().hold(&name);
                // One that was taken here can be held although the pool does not have it any more.
                let worktree = match &record {
                    Some(_) => name,
                    None => pool.known(&name)?,
                };
                if let Some(refused) = not_this_sessions(&worktree, record.as_ref(), self.session) {
                    return Err(Failure::refused("worktree_not_yours", refused));
                }
                WorktreeRelease::Worktree { worktree }
            }
            Releasing::Agent(agent) => WorktreeRelease::Holder {
                holder_session: self.session,
                agent: Some(agent),
            },
        };
        let machine = worktree::machine(&self.locations)?;
        let notes = Mutex::new(Vec::new());
        let note = |text: &str| {
            let mut notes = notes.lock().unwrap_or_else(PoisonError::into_inner);
            notes.push(text.to_owned());
        };
        let released = worktree::release_hold(
            &self.connection,
            &pool,
            machine,
            self.session,
            release,
            &note,
        )
        .await;
        let notes = notes.into_inner().unwrap_or_else(PoisonError::into_inner);
        match released {
            Ok(released) => Ok(WorktreeGivenBack { released, notes }),
            Err(mut failure) => {
                for note in notes {
                    failure.message.push(' ');
                    failure.message.push_str(&note);
                }
                Err(failure)
            }
        }
    }

    /// Every worktree of the checkout's pool and where it stands: prepared or not, who holds it
    /// and why, whether it is set aside as broken, and the branches its work was rescued on.
    ///
    /// # Errors
    /// A [`Failure`] for a directory whose checkout lends no worktrees, or of the call.
    pub async fn worktrees(&self) -> Result<Listing, Failure> {
        let pool = self.pool()?;
        let machine = worktree::machine(&self.locations)?;
        let holds = match worktree::own_holds(&self.connection, &pool, &machine).await {
            Ok(holds) => Some(holds),
            Err(error) if error.is_unavailable() => None,
            Err(error) => return Err(self.connection.failed(error)),
        };
        Ok(worktree::listing(&pool, holds))
    }

    /// The pool of the checkout the tool server runs in, or of the checkout whose worktree that
    /// is.
    fn pool(&self) -> Result<Pool, Failure> {
        let here = self.connection.checkout.as_ref().ok_or_else(|| {
            Failure::config(
                "no_checkout",
                "No .yw.toml governs this directory (nor the older .dibs.toml); start the tool server in a checkout whose repository declares a pool of worktrees in .git/yw/worktrees.toml, or in one of its worktrees.",
            )
        })?;
        Pool::locate(here, self.locations.state_dir()).map(|(pool, _)| pool)
    }
}

/// Why the tools of `session` may not release `worktree`, which this machine records as taken for
/// `record`; `None` when the record names that session or one of its agents.
fn not_this_sessions(
    worktree: &WorktreeName,
    record: Option<&WorktreeHoldRecord>,
    session: SessionId,
) -> Option<String> {
    let held = match record {
        Some(record) if record.session_id == session => return None,
        Some(record) if record.agent.is_some() => {
            format!("{worktree} is held by an agent of another session")
        }
        Some(_) => format!("{worktree} is held by another session"),
        None => format!("This machine records no take of {worktree}"),
    };
    Some(format!(
        "{held}, and these tools release only the worktrees this session took; a person releases any with yw worktree release {worktree}."
    ))
}

/// Runs a take to its end on the calling thread, which may block for as long as the project's
/// commands run, with the notes it made.
fn take_on_a_thread(
    client: &Client,
    pool: &Pool,
    machine: MachineId,
    author: Author,
    ask: &Ask,
) -> Result<(Result<Taken, TakeError>, Vec<String>), Failure> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Failure::config("no_runtime", "The worktree take could not start."))?;
    let notes = std::cell::RefCell::new(Vec::new());
    let note = |text: &str| notes.borrow_mut().push(text.to_owned());
    let taker = Taker {
        client,
        machine,
        pool,
        commands: &ShellCommands,
        leftovers: &UnfinishedCopies::of(pool.checkout().root()),
        clock: &SystemClock,
        author,
        notes: &note,
    };
    let taken = runtime.block_on(taker.take(ask));
    Ok((taken, notes.into_inner()))
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;

    use yw_domain::worktree::AgentKey;

    use super::*;

    fn record(session: u64, agent: Option<&str>) -> WorktreeHoldRecord {
        WorktreeHoldRecord {
            session_id: SessionId(session),
            agent: agent.map(|agent| AgentKey::parse(agent).unwrap()),
            purpose: None,
            item: None,
            item_learned: false,
            managed_run: false,
            taken_at: OffsetDateTime::UNIX_EPOCH,
            reset_done: true,
            code_key: None,
        }
    }

    #[test]
    fn the_tools_release_by_name_only_what_their_session_took() {
        let name = WorktreeName::parse("worktree2").unwrap();
        let mine = SessionId(4);
        assert_eq!(
            not_this_sessions(&name, Some(&record(4, Some("cli-1"))), mine),
            None
        );
        assert_eq!(not_this_sessions(&name, Some(&record(4, None)), mine), None);
        assert_eq!(
            not_this_sessions(&name, Some(&record(5, Some("a1"))), mine).unwrap(),
            "worktree2 is held by an agent of another session, and these tools release only the worktrees this session took; a person releases any with yw worktree release worktree2."
        );
        assert!(
            not_this_sessions(&name, Some(&record(5, None)), mine)
                .unwrap()
                .starts_with("worktree2 is held by another session,")
        );
        assert!(
            not_this_sessions(&name, None, mine)
                .unwrap()
                .starts_with("This machine records no take of worktree2,")
        );
    }
}
