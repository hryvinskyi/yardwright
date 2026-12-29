//! Worktree pools: `worktree take`, `worktree release`, `worktree list`, `worktree prepare`,
//! `worktree beat` and `worktree upkeep`.
//!
//! A checkout whose git directory declares a pool, in the `[worktrees]` table of
//! `yw/worktrees.toml`, lends a fixed pool of long-lived worktrees beside it to its member's
//! sessions and agents, one holder each; the server keeps the holds, this machine keeps the
//! worktrees. Every command run inside one of the pool's worktrees acts on the pool of the checkout
//! that lends it.

pub mod beats;
mod locks;
pub mod pool;
pub mod prepare;
pub mod project;
pub mod rescue;
pub mod select;
pub mod take;
pub mod upkeep;

use std::fmt::Write as _;
use std::path::PathBuf;

use rand::RngExt as _;
use serde::Serialize;

use yw_agent_host::ports::Clock as _;
use yw_client::ClientError;
use yw_client::api::{OwnWorktreeHold, ReleaseWorktreeRequest, WorktreeRelease, WorktreeReleased};
use yw_client::host_process::HostProcesses;
use yw_client::locations::Locations;
use yw_client::state::{BrokenWorktree, WorktreeHoldRecord};
use yw_domain::ids::SessionId;
use yw_domain::report::MachineId;
use yw_domain::slot::Purpose;
use yw_domain::worktree::{AgentKey, AgentKeyError, WorktreeName};

use crate::cli::{WorktreeBeatArgs, WorktreeCommand, WorktreeReleaseArgs, WorktreeTakeArgs};
use crate::commands::run::unfinished_copies::UnfinishedCopies;
use crate::commands::worktree::pool::Pool;
use crate::commands::worktree::project::ShellCommands;
use crate::commands::worktree::rescue::{Author, WorktreeGit};
use crate::commands::worktree::take::{Ask, TakeError, Taken, TakenWorktree, Taker};
use crate::context::{Connection, Context};
use crate::failure::{Failure, Kind, sentence};
use crate::guard::SystemClock;
use crate::guard::machine::machine_id;
use crate::hosts::{self, HostSession};

/// The purpose of a take that names none.
pub const DEFAULT_PURPOSE: &str = "work in a worktree";

/// Makes the key a take mints for a holder that names no agent of its own, so that two takes of
/// one session are two holders.
pub trait IdGen {
    /// A fresh agent key.
    ///
    /// # Errors
    /// [`AgentKeyError`] when the key made breaks the rules of one.
    fn agent_key(&self) -> Result<AgentKey, AgentKeyError>;
}

/// Agent keys from the machine's random number generator: `cli-` and 12 hexadecimal digits.
pub struct RandomIds;

impl IdGen for RandomIds {
    fn agent_key(&self) -> Result<AgentKey, AgentKeyError> {
        let bits = rand::rng().random::<u64>() & 0xffff_ffff_ffff;
        AgentKey::parse(&format!("cli-{bits:012x}"))
    }
}

/// A fresh agent key, so that a take of a holder that names no agent is a holder of its own.
///
/// # Errors
/// A configuration [`Failure`] when no valid key could be made.
pub fn minted(ids: &dyn IdGen) -> Result<AgentKey, Failure> {
    ids.agent_key()
        .map_err(|_| Failure::config("no_agent_key", "No agent key could be made for this take."))
}

/// Runs a worktree command.
///
/// # Errors
/// The command's [`Failure`].
pub async fn run(command: WorktreeCommand, ctx: &Context) -> Result<(), Failure> {
    match command {
        WorktreeCommand::Take(args) => take(args, ctx, &RandomIds).await,
        WorktreeCommand::Release(args) => release(args, ctx).await,
        WorktreeCommand::List => list(ctx).await,
        WorktreeCommand::Prepare(args) => prepare::run(args, ctx).await,
        WorktreeCommand::Beat(args) => beat(&args, ctx),
        WorktreeCommand::Upkeep => upkeep::upkeep(ctx).await,
    }
}

/// Leaves a sign of life in a worktree of the pool, as a tool run in it would.
fn beat(args: &WorktreeBeatArgs, ctx: &Context) -> Result<(), Failure> {
    let (pool, _, _) = locate(ctx)?;
    let name = pool.known(&args.worktree)?;
    pool.files()
        .touch_beat(&name, SystemClock.now(), None)
        .map_err(|error| {
            tracing::debug!(error = %error, "a sign of life could not be left");
            Failure::config(
                "state",
                format!(
                    "No sign of life could be left for {name} in this machine's state directory."
                ),
            )
        })?;
    ctx.printer.show(
        &serde_json::json!({ "worktree": name, "beat": true }),
        || {
            format!(
                "Left a sign of life in {name}; the next sync or upkeep sends it to the server."
            )
        },
    );
    Ok(())
}

/// The pool the current directory belongs to, the worktree it lies in when it is one, and the
/// client's directories.
fn locate(ctx: &Context) -> Result<(Pool, Option<WorktreeName>, Locations), Failure> {
    let here = ctx.checkout()?.ok_or_else(|| {
        Failure::config(
            "no_checkout",
            "No .yw.toml governs this directory (nor the older .dibs.toml); run the command in a checkout whose repository declares a pool of worktrees in .git/yw/worktrees.toml, or in one of its worktrees.",
        )
    })?;
    let locations = ctx.locations()?;
    let (pool, inside) = Pool::locate(&here, locations.state_dir())?;
    if let Some(ignored) = here.ignored_tables() {
        ctx.printer.warn(&ignored);
    }
    Ok((pool, inside, locations))
}

/// This machine's id.
///
/// # Errors
/// A configuration [`Failure`] when it can be neither read nor kept.
pub fn machine(locations: &Locations) -> Result<MachineId, Failure> {
    machine_id(locations.state_dir()).ok_or_else(|| {
        Failure::config(
            "no_machine_id",
            "This machine's id can be neither read nor kept in the state directory, so its worktree pool cannot be named.",
        )
    })
}

async fn take(args: WorktreeTakeArgs, ctx: &Context, ids: &dyn IdGen) -> Result<(), Failure> {
    let (pool, _, locations) = locate(ctx)?;
    let connection = ctx.connect_to(pool.checkout()).await?;
    let machine = machine(&locations)?;
    let session = connection.session_as(host_session(ctx).as_ref()).await?;
    let (agent, minted) = match args.agent {
        Some(agent) => (agent, false),
        None => (minted(ids)?, true),
    };
    let item = match &args.item {
        Some(key) => Some(connection.resolve(key).await?),
        None => None,
    };
    let purpose = match args.purpose {
        Some(purpose) => purpose,
        None => Purpose::parse(DEFAULT_PURPOSE)
            .map_err(|_| Failure::config("invalid_purpose", "Give the take a --purpose."))?,
    };
    let member = &connection.me.member;
    let printer = ctx.printer;
    let notes = |text: &str| printer.note(text);
    let taker = Taker {
        client: &connection.client,
        machine,
        pool: &pool,
        commands: &ShellCommands,
        leftovers: &UnfinishedCopies::of(pool.checkout().root()),
        clock: &SystemClock,
        author: Author::of(member),
        notes: &notes,
    };
    let ask = Ask {
        session,
        agent: Some(agent.clone()),
        purpose,
        item,
        wait: args.wait.unwrap_or_default(),
        deadline: args.deadline,
        poll_every: args.poll_every,
    };
    let taken = took(&connection, taker.take(&ask).await)?;
    if taken.again {
        printer.note(&format!(
            "{} is held by this holder already; it was left as it is.",
            taken.worktree
        ));
    }
    if minted {
        printer.note(&format!(
            "{} is held for the agent {agent}; release it with yw worktree release --agent {agent}, or yw worktree release {}.",
            taken.worktree, taken.worktree
        ));
    }
    printer.show(&taken, || taken.path.display().to_string());
    Ok(())
}

/// What a take came to, as a command or a tool answers it: the worktree made ready, or the
/// [`Failure`] of a pool whose worktrees are all held, of a pool still being prepared, of a
/// worktree that would not become ready, or of the server.
///
/// # Errors
/// The [`Failure`] the take's outcome stands for.
pub fn took(
    connection: &Connection,
    taken: Result<Taken, TakeError>,
) -> Result<TakenWorktree, Failure> {
    match taken {
        Ok(Taken::Took(taken)) => Ok(taken),
        Ok(Taken::Busy { sentence, .. }) => Err(Failure::refused("worktree_busy", sentence)),
        Ok(Taken::Preparing { sentence, .. }) => {
            Err(Failure::refused("worktree_preparing", sentence))
        }
        Err(TakeError::Server(error)) => Err(connection.failed(error)),
        Err(TakeError::Unusable(sentence)) => Err(Failure::refused("worktree_unusable", sentence)),
    }
}

async fn release(args: WorktreeReleaseArgs, ctx: &Context) -> Result<(), Failure> {
    let (pool, inside, locations) = locate(ctx)?;
    let named = match (&args.worktree, &args.agent) {
        (Some(name), _) => Some(name.clone()),
        (None, Some(_)) => None,
        (None, None) => Some(inside.ok_or_else(|| {
            Failure::config(
                "no_worktree_named",
                "Name the worktree to release, or its agent with --agent; outside a worktree of the pool yw cannot tell which.",
            )
        })?),
    };
    let connection = ctx.connect_to(pool.checkout()).await?;
    let machine = machine(&locations)?;
    let session = connection.session_as(host_session(ctx).as_ref()).await?;
    let release = match (named, args.agent) {
        (Some(worktree), _) => {
            is_releasable(&connection, &pool, &machine, &worktree).await?;
            WorktreeRelease::Worktree { worktree }
        }
        (None, agent) => WorktreeRelease::Holder {
            holder_session: session,
            agent,
        },
    };
    let released = release_hold(&connection, &pool, machine, session, release).await?;
    let name = &released.released.worktree;
    ctx.printer.show(&released, || format!("Released {name}."));
    Ok(())
}

/// Whether there may be a hold on the worktree `name` to end: the pool has it, or somebody holds one
/// that the pool does not have any more, by the record of this machine or by the server.
///
/// # Errors
/// The [`Failure`] of a worktree the pool does not have, or of the call.
async fn is_releasable(
    connection: &Connection,
    pool: &Pool,
    machine: &MachineId,
    name: &WorktreeName,
) -> Result<(), Failure> {
    let Err(unknown) = pool.known(name) else {
        return Ok(());
    };
    if pool.files().hold(name).is_some() {
        return Ok(());
    }
    let holds = own_holds(connection, pool, machine).await;
    let holds = holds.map_err(|error| connection.failed(error))?;
    if holds.iter().any(|hold| hold.worktree == *name) {
        Ok(())
    } else {
        Err(unknown)
    }
}

/// The agent host session this command runs in, when the environment names one: a take or a
/// release from a shell the host started is that session's, as its hooks see it, and not the
/// machine's command-line session. It is the session the host process runs now, as its hooks last
/// reported it, which after a `/clear` is no longer the one the shell was started in.
fn host_session(ctx: &Context) -> Option<HostSession> {
    let registry = hosts::registry();
    let named = hosts::session_named(None, &registry, |name| ctx.var(name))?;
    let pid = hosts::host_process(named.host, &registry, |name| ctx.var(name), None);
    let Ok(locations) = ctx.locations() else {
        return Some(named);
    };
    Some(named.following(&HostProcesses::new(locations.state_dir()), pid, None))
}

/// Ends a hold of the pool for the caller's `session`, and forgets what this machine kept of it:
/// the holder's record, and the sign of it being used.
///
/// # Errors
/// The [`Failure`] of the server's refusal or silence.
pub async fn release_hold(
    connection: &Connection,
    pool: &Pool,
    machine: MachineId,
    session: SessionId,
    release: WorktreeRelease,
) -> Result<WorktreeReleased, Failure> {
    let named = match &release {
        WorktreeRelease::Worktree { worktree } => Some(worktree.clone()),
        WorktreeRelease::Holder { .. } => None,
    };
    let request = ReleaseWorktreeRequest {
        session_id: session,
        machine,
        pool: pool.id().clone(),
        release,
    };
    let files = pool.files();
    match connection.client.release_worktree(&request).await {
        Ok(released) => {
            beats::served(pool.state(), SystemClock.now());
            let name = &released.released.worktree;
            if let WorktreeRelease::Holder {
                holder_session,
                agent,
            } = &request.release
                && files
                    .hold(name)
                    .is_some_and(|record| !record.is_of(*holder_session, agent.as_ref()))
            {
                return Ok(released);
            }
            if let Err(error) = files.forget_hold(name) {
                tracing::debug!(error = %error, "a worktree's holder could not be forgotten");
            }
            if let Err(error) = files.mark_free(name, SystemClock.now()) {
                tracing::debug!(error = %error, "a worktree's release could not be recorded");
            }
            Ok(released)
        }
        Err(error) => {
            if error.code() == "worktree_not_held"
                && let Some(name) = &named
                && let Err(io) = files.forget_hold(name)
            {
                tracing::debug!(error = %io, "a worktree's holder could not be forgotten");
            }
            Err(connection.failed(error))
        }
    }
}

/// `yw worktree list`, as `--json` prints it.
#[derive(Debug, Serialize)]
pub struct Listing {
    /// Where the pool's worktrees live.
    root: PathBuf,
    /// Whether the server's holds are in it; when not, only this machine's records are.
    server: bool,
    /// Each worktree of the pool, in order.
    worktrees: Vec<Listed>,
}

/// One worktree of `yw worktree list`.
#[derive(Debug, Serialize)]
struct Listed {
    worktree: WorktreeName,
    path: PathBuf,
    prepared: bool,
    stopped: bool,
    broken: Option<BrokenWorktree>,
    held: Option<OwnWorktreeHold>,
    record: Option<WorktreeHoldRecord>,
    /// Until when no take is given it, though nobody holds it: somebody was at work in it a moment
    /// ago.
    #[serde(with = "time::serde::rfc3339::option")]
    in_use_until: Option<time::OffsetDateTime>,
    rescue_branches: Vec<String>,
}

/// The holds the server keeps on the pool of this machine.
///
/// # Errors
/// The client's error, which [`ClientError::is_unavailable`] tells a server that gave no answer
/// from one that refused.
pub async fn own_holds(
    connection: &Connection,
    pool: &Pool,
    machine: &MachineId,
) -> Result<Vec<OwnWorktreeHold>, ClientError> {
    let answer = connection.client.worktrees(Some(machine)).await?;
    beats::served(pool.state(), SystemClock.now());
    Ok(answer
        .pools
        .into_iter()
        .filter(|own| own.pool == *pool.id())
        .flat_map(|own| own.holds)
        .collect())
}

/// Each worktree of the pool as this machine and, when `holds` are given, the server see it.
pub fn listing(pool: &Pool, holds: Option<Vec<OwnWorktreeHold>>) -> Listing {
    let server = holds.is_some();
    let holds = holds.unwrap_or_default();
    let checkout_git = WorktreeGit::new(pool.checkout().root());
    let files = pool.files();
    let now = SystemClock.now();
    let worktrees = pool
        .names()
        .into_iter()
        .map(|name| {
            let held = holds.iter().find(|hold| hold.worktree == name).cloned();
            let record = files.hold(&name);
            let taken = held.is_some() || record.is_some();
            Listed {
                path: pool.path(&name),
                prepared: pool.is_prepared(&name),
                stopped: files.stopped_at(&name).is_some(),
                broken: files.broken(&name),
                in_use_until: (!taken).then(|| pool.in_use_until(&name, now)).flatten(),
                held,
                record,
                rescue_branches: checkout_git.rescue_branches(&name),
                worktree: name,
            }
        })
        .collect();
    Listing {
        root: pool.settings().root.clone(),
        server,
        worktrees,
    }
}

async fn list(ctx: &Context) -> Result<(), Failure> {
    let (pool, _, locations) = locate(ctx)?;
    let mut holds = None;
    match ctx.connect_to(pool.checkout()).await {
        Ok(connection) => {
            let machine = machine(&locations)?;
            match own_holds(&connection, &pool, &machine).await {
                Ok(own) => holds = Some(own),
                Err(error) if error.is_unavailable() => {
                    ctx.printer.warn(&format!(
                        "{} Only what this machine remembers is shown.",
                        sentence(&error.to_string())
                    ));
                }
                Err(error) => return Err(connection.failed(error)),
            }
        }
        Err(failure) if failure.kind == Kind::Unreachable => {
            ctx.printer.warn(&format!(
                "{} Only what this machine remembers is shown.",
                failure.message
            ));
        }
        Err(failure) => return Err(failure),
    }
    let listing = listing(&pool, holds);
    ctx.printer.show(&listing, || listing_text(&listing));
    Ok(())
}

fn listing_text(listing: &Listing) -> String {
    let mut text = format!("Worktrees in {}:\n", listing.root.display());
    for listed in &listing.worktrees {
        let state = match (listed.prepared, listed.stopped) {
            (false, _) => "not prepared",
            (true, false) => "prepared",
            (true, true) => "prepared, environment stopped",
        };
        let _ = write!(text, "  {}  {state}", listed.worktree);
        match (&listed.held, &listed.record) {
            (Some(hold), _) => {
                let who = hold.agent.as_ref().map_or_else(
                    || format!("the session {}", hold.session),
                    |agent| format!("the agent {agent} of {}", hold.session),
                );
                let _ = write!(
                    text,
                    "; held by {who} for {} since {}",
                    hold.purpose,
                    clock(hold.taken_at)
                );
            }
            (None, Some(record)) if !listing.server => {
                let who = record.agent.as_ref().map_or_else(
                    || "a session".to_owned(),
                    |agent| format!("the agent {agent}"),
                );
                let _ = write!(
                    text,
                    "; taken on this machine for {who} since {}",
                    clock(record.taken_at)
                );
            }
            (None, _) => match listed.in_use_until {
                Some(until) => {
                    let _ = write!(
                        text,
                        "; held by nobody, but somebody was at work in it: it can be taken from {}",
                        clock(until)
                    );
                }
                None => text.push_str("; free"),
            },
        }
        if let Some(broken) = &listed.broken {
            let _ = write!(text, "; set aside as broken: {}", broken.reason);
        }
        if !listed.rescue_branches.is_empty() {
            let _ = write!(text, "; rescued on {}", listed.rescue_branches.join(", "));
        }
        text.push('\n');
    }
    text
}

/// A time as the list shows it: `2026-03-02 09:05 UTC`.
fn clock(at: time::OffsetDateTime) -> String {
    let at = at.to_offset(time::UtcOffset::UTC);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02} UTC",
        at.year(),
        u8::from(at.month()),
        at.day(),
        at.hour(),
        at.minute()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minted_agent_key_is_valid_and_fresh_each_time() {
        let first = RandomIds.agent_key().unwrap();
        let second = RandomIds.agent_key().unwrap();
        assert!(first.as_str().starts_with("cli-"), "{first}");
        assert_ne!(first, second);
    }
}
