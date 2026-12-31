//! What a run can begin from on this machine, by the judgement of a start from there: the open pull requests
//! of the repository, the branches it can go into, and the runs that left work.

use std::cmp::Reverse;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use yw_domain::member::ExternalLogin;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::listener::MachineLack;
use yw_domain::run::starts::{
    OfferedPull, OfferedPulls, OfferedRun, PullsRest, SoughtPull, Starts,
};
use yw_domain::run::{RunReason, RunState};
use yw_run::{ForgeError, NamedPullError, OpenPullRequests, PrState, PullRequest, PullRequests};
use yw_run_local::{Bases, GhForge, RunSettings, Trees};

use super::super::super::journal::Journal;
use super::super::super::journal::record::Record;
use super::super::super::order::{Refusal, places};
use super::super::super::settings::usable_file;
use super::super::branch_names::BranchNames;
use super::super::destination::checkout_forge;
use super::super::layout::runs_root;
use super::super::means::{beside_as_published, checkout_here};
use super::super::publication::forge_failure;
use super::super::saved::principal;
use super::fork_code::ForkRuns;
use super::from_pull;
use super::from_run::{Left, Place, left};
use crate::commands::check::Governed;
use crate::context::Context;
use crate::failure::{Failure, sentence};

/// How long GitHub and the remote may take together: whoever asked waits for a minute.
const PATIENCE: Duration = Duration::from_secs(30);

/// What a run can begin from in the checkout around the directory of `ctx`: the pull requests that `sought`
/// finds, and whatever that is, the branches and the runs of `journals`. What the project protects is read
/// from `governed`. GitHub is not asked where `gh` lacks something for it.
pub(in crate::commands::run) fn offered_here(
    ctx: &Context,
    governed: Result<Governed, Failure>,
    lack: Option<MachineLack>,
    journals: Vec<Journal>,
    sought: Option<&SoughtPull>,
) -> Starts {
    let hidden = places(ctx);
    let told = |failure: &Failure| unread(&Refusal::of(failure, &hidden).why);
    let here = match Here::of(ctx) {
        Ok(here) => here,
        Err(failure) => {
            return Starts {
                pulls: told(&failure),
                branches: Vec::new(),
                all_branches: false,
                runs: Vec::new(),
                all_runs: false,
            };
        }
    };
    let Here { trees, forge, .. } = &here;
    let fork_runs = ForkRuns::of(&here.runs);
    let names = BranchNames::of(&here.runs);
    thread::scope(|scope| {
        let bases = scope.spawn(|| trees.bases_beside(&here.settings.base));
        let open = lack.map_or_else(
            || Ok(forge.open_pull_requests("")),
            |lack| Err(without(lack)),
        );
        let pulls = match (&open, governed) {
            (Err(why), _) => unread(why),
            (Ok(_), Err(failure)) => told(&failure),
            (Ok(open), Ok(governed)) => {
                let protects = |branch: &BranchName| governed.protects(branch);
                let offers = |pull: &PullRequest, state, signed_in: &ExternalLogin| {
                    from_pull::offered(pull.clone(), state, signed_in, &fork_runs, protects)
                };
                offered_pulls(forge, sought, open, offers, &hidden)
            }
        };
        let place = Place {
            checkout: &here.checkout,
            settings: &here.settings,
            repository: Some(&here.repository),
            names: &names,
        };
        let told = match &open {
            Ok(Ok(open)) => Told::Open(open, forge),
            Ok(Err(_)) => Told::Nothing,
            Err(_) => Told::Unasked,
        };
        let (runs, all_runs) = offered_runs(journals, &place, &told);
        let bases = bases.join().ok().and_then(|bases| {
            bases
                .inspect_err(|error| tracing::debug!(%error, "the branches could not be listed"))
                .ok()
        });
        let (branches, all_branches) = offered_branches(bases, &here.repository, &fork_runs);
        Starts {
            pulls,
            branches,
            all_branches,
            runs,
            all_runs,
        }
    })
}

/// The checkout that a run would begin in, by its run settings.
struct Here {
    checkout: PathBuf,
    settings: RunSettings,
    /// Where the work of its runs goes.
    repository: String,
    trees: Trees,
    forge: GhForge,
    /// The runs of this machine, whichever project they are of.
    runs: Vec<Journal>,
}

impl Here {
    fn of(ctx: &Context) -> Result<Self, Failure> {
        let (dirs, checkout) = checkout_here(ctx)?;
        let settings = usable_file(&dirs)?.settings;
        let (until, stop) = (Instant::now() + PATIENCE, Arc::default());
        let trees = Trees::new(&checkout, &runs_root(&checkout));
        let trees = trees.with_budget(until, Arc::clone(&stop));
        let forge = checkout_forge(&trees, &settings)?.with_budget(until, stop);
        let (repository, _) = forge.target().map_err(forge_failure)?;
        let runs = Journal::on_this_machine(ctx.locations()?.state_dir(), &principal(ctx));
        Ok(Self {
            runs,
            repository: repository.to_owned(),
            checkout,
            settings,
            trees,
            forge,
        })
    }
}

/// The pull requests that `sought` finds: the one that it names, or the open ones of whose title, author
/// or branch it is a part, each as it is `offered`. The whole of `open` when nothing is sought.
fn offered_pulls(
    forge: &impl PullRequests,
    sought: Option<&SoughtPull>,
    open: &Result<OpenPullRequests, ForgeError>,
    offered: impl Fn(&PullRequest, PrState, &ExternalLogin) -> OfferedPull,
    hidden: &[PathBuf],
) -> OfferedPulls {
    let not_read = |error: &ForgeError| {
        let why = format!("The pull requests could not be read from GitHub: {error}");
        let failure = Failure::unreachable("pulls_unread", sentence(&why));
        unread(&Refusal::of(&failure, hidden).why)
    };
    let listed = |open: &Result<OpenPullRequests, ForgeError>| match open {
        Ok(open) => {
            let pulls = open.listed.iter();
            let pulls = pulls.map(|pull| offered(pull, PrState::Open, &open.signed_in));
            OfferedPulls::Listed {
                pulls: pulls.collect(),
                rest: open.rest,
            }
        }
        Err(error) => not_read(error),
    };
    let Some(sought) = sought else {
        return listed(open);
    };
    match forge.named_pull_request(sought.as_str()) {
        Ok(named) => OfferedPulls::Listed {
            pulls: vec![offered(&named.pull_request, named.state, &named.signed_in)],
            rest: PullsRest::Nothing,
        },
        Err(NamedPullError::Unnamed) => listed(&forge.open_pull_requests(sought.as_str())),
        Err(error @ (NamedPullError::Elsewhere { .. } | NamedPullError::Unknown(_))) => {
            unread(&sentence(&error.to_string()))
        }
        Err(NamedPullError::Forge(error)) => not_read(&error),
    }
}

/// The branches of the `repository` that a run can go into, and whether these are all of them. One with the
/// work of these `fork_runs` is not among them: nobody can agree to such code where this is shown.
fn offered_branches(
    bases: Option<Bases>,
    repository: &str,
    fork_runs: &ForkRuns,
) -> (Vec<BranchName>, bool) {
    let Some(Bases { mut names, are_all }) = bases else {
        return (Vec::new(), false);
    };
    names.retain(|name| fork_runs.on(Some(repository), name.as_str()).is_none());
    let are_all = are_all && names.len() <= Starts::MAX_BRANCHES;
    names.truncate(Starts::MAX_BRANCHES);
    (names, are_all)
}

/// What the forge told of the pull requests that are open.
enum Told<'a> {
    /// These, and it can be asked about one that is not among them.
    Open(&'a OpenPullRequests, &'a dyn PullRequests),
    /// Nothing this time.
    Nothing,
    /// Nothing, as nobody can ask it from this machine.
    Unasked,
}

/// The runs in `journals` that another can begin from in this `place`, the last started first, and whether
/// these are all of them. Which pull requests are open is known by the list that the forge `told`; it is
/// asked for one that is not in a list which is cut short. Where it told nothing, the journal of the run
/// says. Where nobody can ask it, no run with a pull request is among them: one that begins from it asks.
fn offered_runs(
    mut journals: Vec<Journal>,
    place: &Place<'_>,
    told: &Told<'_>,
) -> (Vec<OfferedRun>, bool) {
    journals.sort_by_cached_key(|journal| Reverse(journal.started_at()));
    let (mut runs, mut are_all) = (Vec::new(), true);
    for journal in journals {
        // One that cannot be read is none to begin from either.
        let Ok(record) = journal.read() else {
            continue;
        };
        match judged(&record, place, told) {
            Judged::Offered(_) if runs.len() == Starts::MAX_RUNS => return (runs, false),
            Judged::Offered(run) => runs.push(run),
            Judged::Refused => {}
            Judged::Unknown => are_all = false,
        }
    }
    (runs, are_all)
}

/// Whether another run can begin from one.
enum Judged {
    Offered(OfferedRun),
    Refused,
    /// The forge did not say how its pull request stands.
    Unknown,
}

fn judged(record: &Record, place: &Place<'_>, told: &Told<'_>) -> Judged {
    // Nobody can agree to the code of a fork where this is shown.
    if record.works_with_fork_code() {
        return Judged::Refused;
    }
    let run = record.progress.run.key();
    let (branch, pull) = match left(record, place.repository, place.names) {
        Err(_) => return Judged::Refused,
        Ok(Left::Here(kept)) => {
            let is_here = place.here(run, kept).is_ok();
            (is_here.then(|| kept.branch.clone()), None)
        }
        Ok(Left::Shown(pull)) => match shown_branch(record, pull, place, told) {
            Ok(branch) => (branch, Some(pull.clone())),
            Err(error) => {
                tracing::debug!(error, %run, "whether another run can begin from it is not known");
                return Judged::Unknown;
            }
        },
    };
    branch.map_or(Judged::Refused, |branch| {
        Judged::Offered(OfferedRun {
            run: run.clone(),
            item: record.item(),
            branch,
            pull,
        })
    })
}

/// The branch of `pull`, the pull request of the run in `record`, as far as it is known to be open; none
/// when another run cannot be based on it.
///
/// # Errors
/// Why it is not known how it stands.
fn shown_branch(
    record: &Record,
    pull: &PrRef,
    place: &Place<'_>,
    told: &Told<'_>,
) -> Result<Option<BranchName>, String> {
    if matches!(record.known_state(), RunState::Merged | RunState::Rejected) {
        return Ok(None);
    }
    let (open, forge) = match told {
        Told::Open(open, forge) => (open, forge),
        Told::Nothing => {
            let published = record.published().map(|(target, _)| &target.branch);
            let is_usable = |branch: &&BranchName| {
                beside_as_published(&place.trees(), place.settings, branch).is_ok()
            };
            return Ok(published.filter(is_usable).cloned());
        }
        Told::Unasked => return Err("the forge cannot be asked from here".to_owned()),
    };
    let run = record.progress.run.key();
    let based_on = |shown: &PullRequest, state| {
        let shown = place.shown(run, shown, state);
        shown.map(|(branch, _)| branch).ok()
    };
    if let Some(shown) = open.listed.iter().find(|shown| shown.reference == *pull) {
        return Ok(based_on(shown, PrState::Open));
    }
    match open.rest {
        PullsRest::Nothing => Ok(None),
        PullsRest::More | PullsRest::NotLookedAt => {
            match forge.named_pull_request(&pull.to_string()) {
                Ok(named) => Ok(based_on(&named.pull_request, named.state)),
                Err(NamedPullError::Forge(error)) => Err(error.to_string()),
                Err(
                    NamedPullError::Unnamed
                    | NamedPullError::Elsewhere { .. }
                    | NamedPullError::Unknown(_),
                ) => Ok(None),
            }
        }
    }
}

/// Why GitHub is not asked.
const fn without(lack: MachineLack) -> &'static str {
    match lack {
        MachineLack::ForgeTool => {
            "The pull requests were not read: gh is not installed on this machine. Install the GitHub CLI there, then run gh auth login."
        }
        MachineLack::ForgeSignIn => {
            "The pull requests were not read: gh is not signed in on this machine. Run gh auth login there."
        }
    }
}

fn unread(why: &str) -> OfferedPulls {
    RunReason::of(why).map_or_else(not_looked_at, |why| OfferedPulls::Unread { why })
}

/// No pull request, and that there may be some.
const fn not_looked_at() -> OfferedPulls {
    OfferedPulls::Listed {
        pulls: Vec::new(),
        rest: PullsRest::NotLookedAt,
    }
}

#[cfg(test)]
#[path = "offered_tests.rs"]
mod tests;
