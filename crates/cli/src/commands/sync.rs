//! `yw sync`: what a hook leaves to the background, done now — the heartbeat when it is due,
//! the settings, status and inbox caches refreshed when they are old, the signs of life left in
//! the worktrees of the project's pools on this machine sent when one is newer than the last
//! sending a minute ago or more, and, with a fresh inbox, the deliveries it owes claimed for the
//! session of a host that can show them.
//!
//! With `--update`, and at most once a day, it also asks the server which client it recommends and,
//! when that is newer than this one, installs it as `yw self-update` would — after the sync lock
//! is let go, so the download keeps no hook's sync waiting — where the platform lets the background
//! install ([`release::BACKGROUND_UPDATE`]); elsewhere it only remembers the version for the brief. The check is made even while the server
//! counts as unreachable, as that is how a client the server no longer serves learns what to
//! update to.
//!
//! Every heartbeat carries the edits the hooks of this machine let through without asking the
//! server since the last heartbeat the server accepted ([`edits`]), so the claims they were made
//! under stay live; once the server accepts it, what it carried is removed, and a heartbeat that
//! failed leaves it for the next. As one sync runs at a time, no record is sent twice.
//!
//! Before a heartbeat it folds what the hooks spooled into the project's report; the heartbeat
//! carries the days of the report that are due
//! ([`report::pending`]), with the machine's hook timings and the id of the machine; a day the
//! server does not answer as accepted stays to be sent again. With `--report`, a heartbeat is sent
//! whenever a day's counts were not sent yet, due or not, so a command of the command line can send
//! what the hooks counted; such a sync that fails for another reason than an unreachable server
//! holds the next one back for ten minutes.
//!
//! A heartbeat is due per session: each session of the machine remembers when it last sent one, so
//! one session's heartbeat holds back none of another's and every session whose hooks run reports
//! its checkout each interval. A heartbeat names the checkout the sync runs in, by its token, and
//! the branch it is on, so the server learns which session works where. A sync with `--report`
//! and no host's session runs only to send the counts and works in no checkout, so its heartbeat
//! names none.
//!
//! With `--heartbeat-only` it sends the session's heartbeat when it is due, with the report it
//! carries, and nothing else, and waits its turn for the lock for up to
//! [`TURN_PATIENCE`]: what a hook starts for its session when another session's sync runs, or ran
//! a moment ago and so did the work done once for the whole machine. A sync a hook starts to do
//! everything due (one that names the host's session) waits as long, since a heartbeat-only sync
//! of another session may take the lock first and hold it while a slow server answers; one run
//! from the command line waits a second.
//!
//! One runs at a time per project (it holds the project's sync lock for its whole run), every
//! call is bounded to two seconds, and while the server counted as unreachable within the last
//! minute nothing is tried. Each answer is written to its cache in one step, so a hook reading
//! it never sees half of one.

use std::path::Path;
use std::time::Duration as StdDuration;

use serde::Serialize;
use time::OffsetDateTime;

use semver::Version;
use yw_agent_host::delivery;
use yw_agent_host::ports::{ClaimedDelivery as GuardClaim, LocalCache, Pending, SessionRef};
use yw_agent_host::timing::HookTimings;
use yw_agent_host::upkeep::{DEFAULT_HEARTBEAT, Due, Freshness, HEARTBEAT_KEPT, circuit_open};
use yw_agent_host::{HostId, SessionKey};
use yw_client::Client;
use yw_client::api::OnBranch;
use yw_client::branch::current_branch;
use yw_client::checkout::Checkout;
use yw_client::update::{Updated, Wanted};
use yw_domain::report::{DayReport, MachineId};
use yw_domain::session::CheckoutToken;

use crate::cli::SyncArgs;
use crate::commands::run::binding::Binding;
use crate::commands::self_update;
use crate::commands::worktree::beats::Beats;
use crate::context::{AGENT, Context};
use crate::failure::{Failure, Kind};
use crate::guard::cache::StateCache;
use crate::guard::checkout_key::checkout_key;
use crate::guard::edits;
use crate::guard::machine::machine_id;
use crate::guard::remote::{Remote, RemoteError};
use crate::guard::report;
use crate::guard::timing;
use crate::guard::upkeep::{DetachedSync, TURN_PATIENCE, take_lock};
use crate::guard::views;
use crate::guard::workspace::GIT_DIR;
use crate::hosts;
use crate::release::{self, BackgroundUpdate};

/// How long a sync run from the command line waits for the project's sync lock, so a person's
/// `yw sync` stays quick.
const LOCK_PATIENCE: StdDuration = StdDuration::from_secs(1);

/// What a sync did.
#[derive(Debug, Default, Serialize)]
struct Synced {
    settings: bool,
    heartbeat: bool,
    status: bool,
    inbox: bool,
    /// How many signs of life left in pool worktrees reached the server.
    worktree_beats: usize,
    /// How many days of the project's report the heartbeat carried.
    reported: usize,
    /// Whether the heartbeat carried edits the hooks let through without asking.
    edits: bool,
    /// How many deliveries it claimed for the session, and how many of them it won.
    claimed: usize,
    won: usize,
    /// What the check for a newer client came to, when one was made.
    #[serde(skip_serializing_if = "Option::is_none")]
    update: Option<String>,
}

/// Runs `yw sync`.
///
/// # Errors
/// A configuration [`Failure`] outside a checkout or without a token; an unreachable one when the
/// server could not be reached, now or within the last minute.
pub async fn sync(args: SyncArgs, ctx: &Context) -> Result<(), Failure> {
    let reporting = args.report;
    let result = sync_now(args, ctx).await;
    if reporting && let (Ok(Some(checkout)), Ok(locations)) = (ctx.checkout(), ctx.locations()) {
        let state = Remote::new(&checkout, &locations, ctx.env()).state;
        match &result {
            Ok(()) => report::note_report_sync_ended(&state, None),
            Err(failure) if failure.kind == Kind::Unreachable => {}
            Err(_) => report::note_report_sync_ended(&state, Some(OffsetDateTime::now_utc())),
        }
    }
    result
}

async fn sync_now(args: SyncArgs, ctx: &Context) -> Result<(), Failure> {
    let binding = Binding::find(ctx.env(), &ctx.cwd)?;
    let run_session = binding.as_ref().and_then(|binding| binding.session);
    let Some(checkout) = ctx.checkout()? else {
        return Err(Failure::config(
            "no_checkout",
            "No .yw.toml was found here or above in this repository (nor the older .dibs.toml); run yw sync inside a checkout.",
        ));
    };
    let remote = Remote::new(&checkout, &ctx.locations()?, ctx.env()).for_run(run_session);
    let lock = take_lock(&remote.state, patience(&args)).map_err(|error| {
        tracing::debug!(error = %error, "the sync lock could not be taken");
        Failure::config(
            "state",
            "The project's sync lock could not be taken on this machine.",
        )
    })?;
    let Some(held) = lock else {
        say(
            &args,
            ctx,
            "Another yw sync is running for this project; it does the work.",
        );
        return Ok(());
    };
    let now = OffsetDateTime::now_utc();
    let cache = StateCache::new(remote.state.clone(), checkout.root());
    let session = session(&args);
    let update_due = binding.is_none()
        && args.update
        && (args.force || Due::at(now, &freshness(&cache, session.as_ref())).update);
    if circuit_open(cache.unreachable_since(), now) {
        let recommended = if update_due {
            recommended(&remote, now).await
        } else {
            None
        };
        drop(held);
        if let Some(latest) = recommended {
            let update = Some(install_recommended(latest, release::BACKGROUND_UPDATE, ctx).await);
            report(
                &args,
                ctx,
                &Synced {
                    update,
                    ..Synced::default()
                },
            );
        }
        return Err(unreachable(
            "The server could not be reached less than a minute ago; nothing was synced.",
        ));
    }
    let due = if args.force {
        Due {
            settings: true,
            heartbeat: true,
            status: true,
            inbox: true,
            update: false,
            worktree_beats: true,
        }
    } else {
        let mut due = Due::at(now, &freshness(&cache, session.as_ref()));
        due.heartbeat |= args.report && report::counts_unsent(&remote.state);
        if args.heartbeat_only {
            due.heartbeat_only()
        } else {
            due
        }
    };
    let due = if run_session.is_some() {
        due.heartbeat_only()
    } else {
        due
    };
    let client = remote.client().map_err(config)?;
    let locations = ctx.locations()?;
    let timings = timing::load(locations.state_dir());
    let machine = machine_id(locations.state_dir());
    let is_never_pushed = run_session.is_some_and(|run| !run.has_work);
    let (token, on) = if (run_session.is_none() && reports_only(&args)) || !due.heartbeat {
        (None, None)
    } else {
        let key = checkout_key(locations.state_dir(), &remote.principal());
        (
            key.and_then(|key| checkout.token(&key)),
            checkout_branch(&checkout, ctx.env().get(GIT_DIR).map(Path::new))
                .filter(|_| !is_never_pushed),
        )
    };
    let checked = Checked {
        checkout: &checkout,
        cache: &cache,
        token: token.as_ref(),
        on: on.as_ref(),
        timings: &timings,
        machine: machine.as_ref(),
        state_base: locations.state_dir(),
    };
    let result = run(&remote, &client, &checked, session.as_ref(), due, now).await;
    let recommended = if update_due {
        recommended(&remote, now).await
    } else {
        None
    };
    drop(held);
    let update = match recommended {
        Some(latest) => Some(install_recommended(latest, release::BACKGROUND_UPDATE, ctx).await),
        None => None,
    };
    match result {
        Ok(mut synced) => {
            if let Err(error) = remote.state.clear_unreachable() {
                tracing::debug!(error = %error, "the unreachable mark could not be cleared");
            }
            synced.update = update;
            report(&args, ctx, &synced);
            Ok(())
        }
        Err(RemoteError::Client(error)) if error.is_unavailable() => {
            cache.mark_unreachable(now);
            Err(Failure::from(error))
        }
        Err(RemoteError::Client(error)) => Err(Failure::from(error)),
        Err(RemoteError::Config(text)) => Err(Failure::config("sync", text)),
    }
}

/// Starts, in the background, the sync that sends what the hooks of the checkout's project counted
/// and no heartbeat carried yet. Nothing happens outside a checkout, when everything was sent, or
/// within ten minutes of the start of such a sync that then failed, until one succeeds.
pub fn report_later(ctx: &Context) {
    let (Ok(Some(checkout)), Ok(locations)) = (ctx.checkout(), ctx.locations()) else {
        return;
    };
    let remote = Remote::new(&checkout, &locations, ctx.env());
    let now = OffsetDateTime::now_utc();
    if !report::counts_unsent(&remote.state) || !report::report_sync_may_start(&remote.state, now) {
        return;
    }
    let sync = DetachedSync::new(remote.state.clone(), checkout.root());
    match sync.start_reporting() {
        Ok(true) => report::note_report_sync_started(&remote.state, now),
        Ok(false) => {}
        Err(error) => tracing::debug!(error = %error, "the sync that reports could not start"),
    }
}

/// Asks the server which client it recommends and remembers the answer, which starts the day
/// until the next check; answers the recommended version when it is newer than this one.
async fn recommended(remote: &Remote, now: OffsetDateTime) -> Option<Version> {
    let client = match remote.client() {
        Ok(client) => client,
        Err(error) => {
            tracing::debug!(error = ?error, "no client to ask for the recommended version");
            return None;
        }
    };
    let versions = match client.versions().await {
        Ok(versions) => versions,
        Err(error) => {
            tracing::debug!(
                code = error.code(),
                "the recommended version could not be asked for"
            );
            return None;
        }
    };
    if let Err(error) = remote.state.remember_versions(&versions, now) {
        tracing::debug!(error = %error, "the client versions could not be remembered");
    }
    let installed = release::installed().ok()?;
    versions.latest_client.filter(|latest| *latest > installed)
}

/// Installs the recommended version as `yw self-update --version` would, where the platform lets
/// the background install, and says what came of it.
async fn install_recommended(latest: Version, policy: BackgroundUpdate, ctx: &Context) -> String {
    if policy == BackgroundUpdate::NotifyOnly {
        return notify_only(&latest);
    }
    match self_update::install(Wanted::Exactly(latest.clone()), ctx).await {
        Ok(Updated::Installed {
            from,
            to,
            other_kept,
        }) => {
            let kept = other_kept.map_or_else(String::new, |kept| {
                format!(" {}", crate::failure::sentence(&kept.to_string()))
            });
            format!("Updated yw from {from} to {to}.{kept}")
        }
        Ok(Updated::Current(version)) => format!("yw {version} is installed."),
        Err(failure) => {
            tracing::debug!(
                code = failure.code,
                "the recommended version was not installed"
            );
            format!("yw {latest} was not installed: {}", failure.message)
        }
    }
}

/// What the background says of a recommended version it does not install.
fn notify_only(latest: &Version) -> String {
    format!("yw {latest} is recommended; run yw self-update in a terminal to install it.")
}

/// The checkout a sync runs in, what the guard remembers of its project, the token the checkout
/// is named by and the branch it is on when its heartbeat names them, the machine's hook timings,
/// its id and the state directory of the client.
struct Checked<'a> {
    checkout: &'a Checkout,
    cache: &'a StateCache,
    token: Option<&'a CheckoutToken>,
    on: Option<&'a OnBranch>,
    timings: &'a HookTimings,
    machine: Option<&'a MachineId>,
    state_base: &'a Path,
}

async fn run(
    remote: &Remote,
    client: &Client,
    checked: &Checked<'_>,
    session: Option<&SessionRef>,
    due: Due,
    now: OffsetDateTime,
) -> Result<Synced, RemoteError> {
    let mut synced = Synced::default();
    if due.settings {
        remote.me(client, checked.checkout, now).await?;
        synced.settings = true;
    }
    if let Some(session) = session.filter(|_| due.heartbeat) {
        let id = remote.session(client, session).await?;
        report::fold(&remote.state, now);
        let reports = report::pending(&remote.state, checked.timings, now);
        let carried = checked.machine.map_or(&[][..], |_| &reports[..]);
        let recorded = if remote.run_session().is_some() {
            edits::Recorded::default()
        } else {
            edits::recorded(&remote.state)
        };
        let answer = client
            .heartbeat(
                id,
                checked.token,
                checked.on,
                checked.machine,
                carried,
                &recorded.edits,
            )
            .await?;
        edits::sent(&recorded);
        synced.edits = !recorded.edits.is_empty();
        let accepted: Vec<DayReport> = reports
            .into_iter()
            .filter(|report| answer.reports_accepted.contains(&report.day))
            .collect();
        report::mark_sent(&remote.state, &accepted, now);
        synced.reported = accepted.len();
        let keep = checked
            .cache
            .settings()
            .ok()
            .flatten()
            .map_or(HEARTBEAT_KEPT, |cached| cached.value.settings.stale_after());
        if let Err(error) =
            remote
                .state
                .remember_heartbeat(session.host.as_str(), session.key.as_str(), now, keep)
        {
            tracing::debug!(error = %error, "the heartbeat could not be remembered");
        }
        synced.heartbeat = true;
    }
    if due.worktree_beats
        && let (Some(session), Some(machine)) = (session, checked.machine)
    {
        let sender = remote.session(client, session).await?;
        let beats = Beats {
            client,
            state: &remote.state,
            sender,
            machine,
            state_base: checked.state_base,
            tell: &|text| tracing::warn!("{text}"),
        };
        synced.worktree_beats = beats.send(now).await?.beats;
    }
    if due.status {
        let status = client.status().await?;
        if let Err(error) = remote.state.remember_status(&status, now) {
            tracing::debug!(error = %error, "the status could not be cached");
        }
        synced.status = true;
    }
    if due.inbox {
        let inbox = client.inbox(views::GUARD_INBOX).await?;
        if let Err(error) = remote.state.remember_inbox(&inbox, now) {
            tracing::debug!(error = %error, "the inbox could not be cached");
        }
        synced.inbox = true;
        if let Some(session) = session.filter(|session| delivers_to(session)) {
            claim_deliveries(remote, client, session, now, &mut synced).await?;
        }
    }
    Ok(synced)
}

/// The repository of the checkout and the branch it is on, for the heartbeat: the repository its
/// configuration names, or the one repository of a project that lists none. Nothing on a detached
/// head.
fn checkout_branch(checkout: &Checkout, git_dir: Option<&Path>) -> Option<OnBranch> {
    let branch = current_branch(checkout.root(), git_dir)?;
    Some(OnBranch {
        repo: checkout.named_repo(),
        branch,
    })
}

/// Whether the session's host can be shown what is delivered between its tool calls.
fn delivers_to(session: &SessionRef) -> bool {
    hosts::registry()
        .get(session.host.as_str())
        .is_some_and(|adapter| delivery::can_deliver(adapter.capabilities()))
}

/// Claims, for `session`, the deliveries the freshly cached inbox owes the member that this machine
/// has not claimed yet, and remembers each one won or lost beside the inbox, so the session's next
/// hook on its main thread shows what it won. One kept for a while for another session is not
/// remembered, so a later sync claims it again once that session had its chance. A server that stops answering ends the claims; what
/// was claimed until then is remembered.
async fn claim_deliveries(
    remote: &Remote,
    client: &Client,
    session: &SessionRef,
    now: OffsetDateTime,
    synced: &mut Synced,
) -> Result<(), RemoteError> {
    let (Some(cached), Some(member)) = (remote.state.inbox(), remote.state.member()) else {
        return Ok(());
    };
    let view = views::inbox(&cached.inbox, &cached.claims);
    let picks = delivery::to_claim(&view, &member);
    if picks.is_empty() {
        return Ok(());
    }
    let mut claims = delivery::kept_claims(view.claims, now);
    let id = remote.session(client, session).await?;
    let mut failure = None;
    for pending in picks {
        let answer = match &pending {
            Pending::Message(message) => client.deliver_message(message.message, id).await,
            Pending::Offer(offer) => client.deliver_offer(&offer.slot, offer.until, id).await,
        };
        let won = match answer {
            Ok(_) => true,
            Err(error) if error.is_unavailable() => {
                failure = Some(error);
                break;
            }
            Err(error) if error.code() == "reserved" => {
                tracing::debug!("a delivery is kept for a while for another session");
                continue;
            }
            Err(error) => {
                tracing::debug!(code = error.code(), "a delivery went to another session");
                false
            }
        };
        synced.claimed += 1;
        synced.won += usize::from(won);
        claims.push(GuardClaim {
            pending,
            host: session.host.as_str().to_owned(),
            session: session.key.clone(),
            won,
            at: now,
        });
    }
    let remembered: Vec<_> = claims.iter().map(views::remembered).collect();
    if let Err(error) = remote.state.remember_claims(&remembered) {
        tracing::debug!(error = %error, "the claimed deliveries could not be remembered");
    }
    failure.map_or(Ok(()), |error| Err(RemoteError::Client(error)))
}

/// When each cache was filled, the heartbeat interval from the cached settings, and when
/// `session` last sent a heartbeat; a sync for no session has none to send.
fn freshness(cache: &StateCache, session: Option<&SessionRef>) -> Freshness {
    let settings = cache.settings().ok().flatten();
    Freshness {
        heartbeat_every: settings.as_ref().map_or(DEFAULT_HEARTBEAT, |cached| {
            cached.value.settings.heartbeat_every()
        }),
        last_heartbeat: session.and_then(|session| cache.last_heartbeat(session)),
        settings_at: settings.as_ref().map(|cached| cached.at),
        status_at: cache.status().map(|cached| cached.at),
        inbox_at: cache.inbox().map(|cached| cached.at),
        versions_at: cache.versions_checked_at(),
        newest_worktree_beat: cache.newest_worktree_beat(),
        worktree_beats_sent_at: cache.worktree_beats_sent_at(),
    }
}

/// Whether a host's hook started the sync: a hook names its host's session, the command line
/// names none.
const fn for_a_hook(args: &SyncArgs) -> bool {
    args.session.is_some()
}

/// How long the sync waits for the project's sync lock: [`TURN_PATIENCE`] for a sync of one
/// session's heartbeat and for one a hook started, as a heartbeat-only sync of another session
/// may hold the lock for as long as its server takes to answer; [`LOCK_PATIENCE`] for one run
/// from the command line.
const fn patience(args: &SyncArgs) -> StdDuration {
    if args.heartbeat_only || for_a_hook(args) {
        TURN_PATIENCE
    } else {
        LOCK_PATIENCE
    }
}

/// Whether the sync runs only to send what the hooks counted: one started with `--report` for no
/// host's session acts as the command line's session, which works in no checkout of its own then,
/// so its heartbeat names no checkout and no branch.
const fn reports_only(args: &SyncArgs) -> bool {
    args.report && !for_a_hook(args)
}

/// The session the heartbeat is for: the host's session the command names, or this machine's
/// command-line session when it names none. A host this yw does not link, or a session id no
/// host could have sent, has no session to keep alive.
fn session(args: &SyncArgs) -> Option<SessionRef> {
    let (Some(host), Some(key)) = (args.host.as_deref(), args.session.as_deref()) else {
        return SessionKey::parse(AGENT).map(|key| SessionRef {
            host: HostId::new(AGENT),
            key,
        });
    };
    let host = hosts::registry().get(host)?.id();
    SessionKey::parse(key).map(|key| SessionRef { host, key })
}

fn config(error: RemoteError) -> Failure {
    match error {
        RemoteError::Config(text) => Failure::config("credentials", text),
        RemoteError::Client(error) => Failure::from(error),
    }
}

fn unreachable(message: &str) -> Failure {
    Failure {
        kind: Kind::Unreachable,
        code: "unreachable".to_owned(),
        message: message.to_owned(),
        told: None,
        details: None,
        answered: false,
        is_undone: false,
    }
}

fn say(args: &SyncArgs, ctx: &Context, text: &str) {
    if !args.quiet {
        ctx.printer.show(
            &serde_json::json!({"synced": false, "message": text}),
            || text.to_owned(),
        );
    }
}

fn report(args: &SyncArgs, ctx: &Context, synced: &Synced) {
    if args.quiet {
        return;
    }
    let done: Vec<&str> = [
        (synced.settings, "settings"),
        (synced.heartbeat, "heartbeat"),
        (synced.status, "status"),
        (synced.inbox, "inbox"),
        (synced.worktree_beats > 0, "worktree beats"),
    ]
    .iter()
    .filter(|(did, _)| *did)
    .map(|(_, what)| *what)
    .collect();
    ctx.printer.show(synced, || {
        let mut text = if done.is_empty() {
            "Nothing was due.".to_owned()
        } else {
            format!("Synced: {}.", done.join(", "))
        };
        if synced.reported > 0 {
            text.push_str(&format!(" Reported {} days of counts.", synced.reported));
        }
        if synced.claimed > 0 {
            text.push_str(&format!(
                " Claimed {} deliveries for the session, {} of them its own to show.",
                synced.claimed, synced.won
            ));
        }
        if let Some(update) = &synced.update {
            text.push(' ');
            text.push_str(update);
        }
        text
    });
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::output::Printer;

    #[test]
    fn a_background_that_only_tells_installs_nothing_and_says_how_to_update() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Context::new(
            HashMap::new(),
            dir.path().to_path_buf(),
            Printer::new(false, false),
            yw_client::ClientOptions::default(),
        );
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let said = runtime.block_on(install_recommended(
            Version::new(9, 0, 0),
            BackgroundUpdate::NotifyOnly,
            &ctx,
        ));
        assert_eq!(said, notify_only(&Version::new(9, 0, 0)));
        assert!(said.contains("run yw self-update"), "{said}");
        assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none());
    }
}
