//! Which changes make a candidate: the file that says how, the list of them, and what each needs.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use yw_candidate::{Candidate, CandidateId, Change, ChangeName, Need, Problem, arrange};
use yw_client::git_dirs::GitDirs;
use yw_client::paths::{own_dir, plain};
use yw_domain::item::ItemKey;
use yw_run_local::{
    Environment, FoundBase, ListedChange, PlacingError, ReleaseFile, ReleaseScenario, TreeError,
    Trees, named_changes, place_changes, title_of,
};

use super::items::{BlockersRead, needs_of_items};
use crate::cli::ComposeArgs;
use crate::commands::stop_signals::signals;
use crate::commands::trees_root::runs_root;
use crate::context::Context;
use crate::failure::{Failure, sentence};

/// How long the project's command and the remotes may take together.
const PATIENCE: Duration = Duration::from_secs(15 * 60);

/// Changes that can be joined, with all that a person is told of them.
pub(super) struct Composed {
    /// How they are joined and checked.
    pub(super) scenario: ReleaseScenario,
    /// What they are joined to.
    pub(super) base: FoundBase,
    /// They, in the order in which they are joined.
    pub(super) order: Vec<ComposedChange>,
    /// Those named that the base holds already.
    pub(super) in_base: Vec<ComposedChange>,
    /// Those that the person left out.
    pub(super) left_out: BTreeSet<ChangeName>,
    /// How much is known of what their items wait for.
    pub(super) blockers: BlockersRead,
    /// The candidate that they make.
    pub(super) candidate: Candidate,
    /// What it is known by.
    pub(super) id: CandidateId,
}

/// One of the changes.
pub(super) struct ComposedChange {
    /// What it is called, where it is and what it needs.
    pub(super) change: Change,
    /// What it is about.
    pub(super) title: String,
    /// The item it was made for.
    pub(super) item: Option<ItemKey>,
}

/// Puts together the candidate that `args` ask for. Nothing is joined.
///
/// # Errors
/// A [`Failure`] naming all that keeps the changes from being joined, or what could not be asked.
pub(super) async fn compose(args: ComposeArgs, ctx: &Context) -> Result<Composed, Failure> {
    let dirs = checkout_around(ctx)?;
    let (stop, _heard) = signals();
    let composed = compose_until(&stop, args, &dirs, ctx).await;
    if stop.load(Ordering::SeqCst) {
        return Err(Failure::unreachable("stopped", "Stopped."));
    }
    composed
}

/// The checkout that the command was given in.
pub(super) fn checkout_around(ctx: &Context) -> Result<GitDirs, Failure> {
    GitDirs::around(&ctx.cwd)
        .ok_or_else(|| Failure::config("no_checkout", "No git checkout was found."))
}

/// As [`compose`], in the checkout of `dirs`. What it waits for is ended by `stop`.
pub(super) async fn compose_until(
    stop: &Arc<AtomicBool>,
    args: ComposeArgs,
    dirs: &GitDirs,
    ctx: &Context,
) -> Result<Composed, Failure> {
    let scenario = scenario_called(&args.name, dirs)?;
    let checkout = dirs.work_tree();
    let trees = Trees::new(checkout, &runs_root(checkout))
        .with_budget(Instant::now() + PATIENCE, Arc::clone(stop));
    let listed = if args.changes.is_empty() {
        listed_by(&scenario, checkout, stop, ctx)?
    } else {
        named_changes(&trees, args.changes).map_err(|error| not_placed(&error))?
    };
    let placed = place_changes(&trees, &scenario.base, &listed);
    let placed = placed.map_err(|error| not_placed(&error))?;
    let mut items = needs_of_items(&listed, stop, ctx).await?;
    let changes = placed.changes.into_iter().map(|mut change| {
        change
            .needs
            .extend(items.of.remove(&change.name).unwrap_or_default());
        change.needs = merged(change.needs);
        change
    });
    let left_out: BTreeSet<ChangeName> = args.without.into_iter().collect();
    let arranged = arrange(changes.collect(), &left_out).map_err(|wrong| not_joined(&wrong))?;
    let candidate = Candidate::new(
        placed.base.revision.clone(),
        &arranged.order,
        scenario.checked_by.clone(),
        scenario.recipient.clone(),
    );
    let id = candidate
        .id()
        .map_err(|error| Failure::config("no_candidate_id", error.to_string()))?;
    let told = |changes: Vec<Change>| -> Result<Vec<ComposedChange>, Failure> {
        let told = changes.into_iter().map(|change| {
            let entry = listed.iter().find(|entry| entry.name == change.name);
            Ok(ComposedChange {
                title: match entry {
                    Some(entry) => title_of(&trees, entry).map_err(|error| git_failed(&error))?,
                    None => String::new(),
                },
                item: entry.and_then(|entry| entry.item.clone()),
                change,
            })
        });
        told.collect()
    };
    Ok(Composed {
        base: placed.base,
        order: told(arranged.order)?,
        in_base: told(arranged.in_base)?,
        left_out,
        blockers: items.read,
        candidate,
        id,
        scenario,
    })
}

/// What the file of the repository says of the candidate called `name`.
fn scenario_called(name: &str, dirs: &GitDirs) -> Result<ReleaseScenario, Failure> {
    let path = own_dir(&plain(dirs.common_dir())).join(ReleaseFile::NAME);
    let shown = path.display();
    let text = fs::read_to_string(&path).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            return Failure::config(
                "no_release_file",
                format!(
                    "There is no {shown}. It says what changes are joined to and which commands check them."
                ),
            );
        }
        Failure::config(
            "release_file_unreadable",
            format!("{shown} cannot be read: {error}."),
        )
    })?;
    let file = ReleaseFile::parse(&text).map_err(|error| {
        Failure::config(
            "invalid_release_file",
            format!("{shown} is not valid: {error}"),
        )
    })?;
    file.named(name).cloned().ok_or_else(|| {
        let names: Vec<&str> = file.names().collect();
        Failure::config(
            "no_such_candidate",
            format!(
                "{shown} has no candidate {name}. It has: {}.",
                names.join(", ")
            ),
        )
    })
}

/// The changes that the project's command lists for `scenario`, asked at the top of `checkout`.
fn listed_by(
    scenario: &ReleaseScenario,
    checkout: &Path,
    stop: &AtomicBool,
    ctx: &Context,
) -> Result<Vec<ListedChange>, Failure> {
    let Some(changes) = &scenario.changes else {
        return Err(Failure::config(
            "no_changes_named",
            format!(
                "No command lists the changes of {}. Name each with --change.",
                scenario.name
            ),
        ));
    };
    let own = |name: &str| ctx.var(name).map(OsString::from);
    let environment = Environment::new(&own, &changes.variables);
    changes
        .list(checkout, &environment, stop)
        .map_err(|error| Failure::config("changes_not_listed", sentence(&error.to_string())))
}

/// `needs` with each thing needed once, and all the places from which that is known.
fn merged(needs: Vec<Need>) -> Vec<Need> {
    let mut merged: Vec<Need> = Vec::with_capacity(needs.len());
    for need in needs {
        match merged.iter_mut().find(|other| other.of == need.of) {
            Some(other) => {
                other.known_from.push_str("; ");
                other.known_from.push_str(&need.known_from);
            }
            None => merged.push(need),
        }
    }
    merged
}

/// That the changes do not go together, with every reason.
fn not_joined(problems: &[Problem]) -> Failure {
    Failure::config(
        "changes_not_joinable",
        reasons("These changes cannot be joined", problems),
    )
}

fn not_placed(error: &PlacingError) -> Failure {
    match error {
        PlacingError::Misplaced(wrong) => Failure::config(
            "changes_not_found",
            reasons("These changes cannot be used", wrong),
        ),
        PlacingError::Git(error) => git_failed(error),
    }
}

pub(super) fn git_failed(error: &TreeError) -> Failure {
    if matches!(error, TreeError::RemoteOutOfTime) {
        return Failure::unreachable(
            "remote_out_of_time",
            "The remote did not give the commits in time.",
        );
    }
    Failure::config("git_failed", format!("Git could not do its part: {error}."))
}

/// `what` with a line for each of the reasons.
fn reasons<T: ToString>(what: &str, reasons: &[T]) -> String {
    let lines = reasons.iter().map(|one| format!("\n  {}", one.to_string()));
    format!("{what}:{}", lines.collect::<String>())
}
