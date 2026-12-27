//! An order somebody gave in the browser, as this machine keeps it while it is carried out: a
//! directory of its own, `<state>/run-orders/<project>/<order>/`, that only its user can read.
//!
//! - `order.json`: what is to be done, under which key a run begins, and whose listener takes it;
//! - `started`: that its process was begun, written before the process is, so that no order begins a
//!   second one;
//! - `lock`: held by that process for as long as it lives, from the first thing it does;
//! - `word.json`: how the order went, said once;
//! - `output`: what the process printed. It stays here: no line of it is sent anywhere.

mod said;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use yw_client::state::{read_json, write_json_durably};
use yw_domain::area::QualifiedArea;
use yw_domain::ids::{ItemId, RunOrderId};
use yw_domain::radar::BranchName;
use yw_domain::run::RunReason;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::order::ItemDigest;
use yw_domain::session::CheckoutToken;
use yw_run::{Run, RunKey};

use super::journal::envelope::NewerRun;
use super::lock::release;
use crate::context::Context;
use crate::failure::Failure;

pub(super) use said::{Refusal, SAID_THERE, places};

const ORDER: &str = "order.json";
const STARTED: &str = "started";
const LOCK: &str = "lock";
const WORD: &str = "word.json";
const OUTPUT: &str = "output";

/// How long what is left of an order is kept.
const KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// What is to be done, and the run it is done to or begins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Wanted {
    /// Begin a run of an item.
    Start {
        /// The item.
        item: ItemId,
        /// The areas its claim declares beside the item's own.
        areas: BTreeSet<QualifiedArea>,
        /// What the item said to the member who asked.
        seen: ItemDigest,
        /// The branch it works from; `None` for the one the settings name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<BranchName>,
        /// The profile whose agents do the work; `None` for those the settings name for every run.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<ProfileName>,
        /// The key it begins under.
        run: RunKey,
    },
    /// Stop a run.
    Stop {
        /// The run.
        run: RunKey,
    },
    /// Have a run go on.
    Resume {
        /// The run.
        run: RunKey,
    },
    /// Bring what the base got into the branch of a run.
    BringInBase {
        /// The run.
        run: RunKey,
    },
}

impl Wanted {
    /// The run.
    pub(super) fn run(&self) -> &RunKey {
        match self {
            Self::Start { run, .. }
            | Self::Stop { run }
            | Self::Resume { run }
            | Self::BringInBase { run } => run,
        }
    }
}

/// An order as it is written down.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Kept {
    /// The checkout it was given to: the listeners of one project share the directory.
    pub(super) listener: CheckoutToken,
    /// What is to be done.
    #[serde(flatten)]
    pub(super) wanted: Wanted,
}

/// How an order went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "word", rename_all = "snake_case")]
pub(super) enum Word {
    /// The run began, was stopped or goes on.
    Begun,
    /// It did not.
    Refused {
        /// Why.
        #[serde(flatten)]
        refusal: Refusal,
        /// Whether the sentence sends its reader to what the process printed.
        #[serde(default)]
        in_output: bool,
    },
}

impl Word {
    /// That the order was not carried out, and why.
    pub(super) fn refused(refusal: impl Into<Refusal>) -> Self {
        Self::Refused {
            refusal: refusal.into(),
            in_output: false,
        }
    }

    /// That nobody knows why the order was not carried out, and that `output` may tell.
    pub(super) fn unexplained(output: &str) -> Self {
        Self::Refused {
            refusal: format!(
                "Its process ended without saying why; what it printed is in {output}, in the state directory of yw on that machine."
            )
            .into(),
            in_output: true,
        }
    }

    /// Why it was not carried out, as the server is told; none when it was.
    pub(super) fn reason(&self) -> Option<RunReason> {
        match self {
            Self::Begun => None,
            Self::Refused { refusal, .. } => {
                RunReason::of(&refusal.why).or_else(|| RunReason::of("It was not carried out."))
            }
        }
    }

    /// Why it was not carried out, for whoever is at this machine; none when it was.
    pub(super) fn in_full(&self) -> Option<&str> {
        match self {
            Self::Begun => None,
            Self::Refused { refusal, .. } => Some(refusal.in_full()),
        }
    }
}

/// The directory of one order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OrderDir {
    path: PathBuf,
}

/// The hold on an order: whoever has it is the one that carries it out or answers for it.
#[derive(Debug)]
pub(super) struct Hold(File);

impl Drop for Hold {
    fn drop(&mut self) {
        release(&self.0);
    }
}

impl OrderDir {
    /// The directory of the order `id` among those in `orders`, whether it exists or not.
    pub(super) fn of(orders: &Path, id: RunOrderId) -> Self {
        Self {
            path: orders.join(id.to_string()),
        }
    }

    /// Every order that is written down in `orders`.
    pub(super) fn all(orders: &Path) -> Vec<(RunOrderId, Self)> {
        fs::read_dir(orders)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .map(|id| (RunOrderId(id), Self::of(orders, RunOrderId(id))))
            .collect()
    }

    /// Where it is.
    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    /// Writes the order down before anything is asked of the server for it.
    ///
    /// # Errors
    /// The file system's failure.
    pub(super) fn write(&self, kept: &Kept) -> io::Result<()> {
        private_dir(&self.path)?;
        write_json_durably(&self.path.join(ORDER), kept)?;
        sync(self.path.parent())
    }

    /// The order; none when it is not written down here, or no longer.
    pub(super) fn kept(&self) -> Option<Kept> {
        read_json(&self.path.join(ORDER))
    }

    /// Marks that its process is begun, for good, before it is.
    ///
    /// # Errors
    /// [`io::ErrorKind::AlreadyExists`] when one was begun already; the file system's failure.
    pub(super) fn start(&self) -> io::Result<()> {
        private(OpenOptions::new().write(true).create_new(true))
            .open(self.path.join(STARTED))?
            .sync_all()?;
        sync(Some(&self.path))
    }

    /// Whether a process was begun for it.
    pub(super) fn is_started(&self) -> bool {
        self.path.join(STARTED).exists()
    }

    /// When a process was begun for it; none when none was.
    pub(super) fn started_at(&self) -> Option<SystemTime> {
        let started = fs::metadata(self.path.join(STARTED)).ok()?;
        started.modified().ok()
    }

    /// The hold on it; none while a process has it.
    ///
    /// # Errors
    /// The file system's failure, also when the order is not here any more.
    pub(super) fn hold(&self) -> io::Result<Option<Hold>> {
        let file = private(OpenOptions::new().write(true).create(true).truncate(false))
            .open(self.path.join(LOCK))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Hold(file))),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    /// How it went; none until that is said.
    pub(super) fn word(&self) -> Option<Word> {
        read_json(&self.path.join(WORD))
    }

    /// Says how it went.
    ///
    /// # Errors
    /// The file system's failure.
    pub(super) fn say(&self, word: &Word) -> io::Result<()> {
        write_json_durably(&self.path.join(WORD), word)
    }

    /// The file for what its process prints.
    ///
    /// # Errors
    /// The file system's failure.
    pub(super) fn output(&self) -> io::Result<File> {
        output_in(&self.path)
    }

    /// Where that file is, told from the state directory `state`.
    pub(super) fn output_from(&self, state: &Path) -> String {
        let output = self.path.join(OUTPUT);
        let told = output.strip_prefix(state).unwrap_or(Path::new(OUTPUT));
        told.display().to_string()
    }

    /// Clears it away.
    pub(super) fn remove(&self) {
        self.keep_output();
        if let Err(error) = fs::remove_dir_all(&self.path)
            && error.kind() != io::ErrorKind::NotFound
        {
            tracing::debug!(%error, "an order could not be cleared away");
        }
    }

    /// Clears away the order and keeps what its process printed, for whoever is told to look there.
    pub(super) fn keep_output(&self) {
        // The order goes first: a process that finds no word here must find no order either.
        for name in [ORDER, STARTED, WORD, LOCK] {
            if let Err(error) = fs::remove_file(self.path.join(name))
                && error.kind() != io::ErrorKind::NotFound
            {
                tracing::debug!(%error, name, "a file of an order could not be removed");
            }
        }
    }
}

/// An empty file `output` in the private directory `dir`, made when missing.
///
/// # Errors
/// The file system's failure.
pub(super) fn output_in(dir: &Path) -> io::Result<File> {
    private_dir(dir)?;
    private(OpenOptions::new().write(true).create(true).truncate(true)).open(dir.join(OUTPUT))
}

/// Clears away what is left in `orders` of what ended long before `now`.
pub(super) fn clear_old(orders: &Path, now: SystemTime) {
    for entry in fs::read_dir(orders).into_iter().flatten().flatten() {
        let written = entry.metadata().and_then(|entry| entry.modified());
        let is_old = written.is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > KEPT));
        let dir = OrderDir { path: entry.path() };
        if is_old && let Ok(Some(_hold)) = dir.hold() {
            dir.remove();
        }
    }
}

fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    options.mode(0o600)
}

fn private_dir(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

/// Makes the names in a directory survive a power cut.
fn sync(dir: Option<&Path>) -> io::Result<()> {
    dir.map_or(Ok(()), |dir| File::open(dir)?.sync_all())
}

/// Whether a run of `item` may begin here under `key`, beside the runs that are written down here:
/// the server cannot know of one it has not heard of yet.
///
/// # Errors
/// The refusal that names the run in the way.
pub(super) fn may_begin(runs: &[Run], key: &RunKey, item: ItemId) -> Result<(), Failure> {
    if runs.iter().any(|run| run.key() == key) {
        return Err(Failure::refused(
            "run_already_begun",
            format!("Run {key} was already begun on this machine, so it is not begun again."),
        ));
    }
    match runs
        .iter()
        .find(|run| run.item() == item && run.state().is_open())
    {
        Some(run) => Err(Failure::refused(
            "run_at_work",
            format!(
                "Run {} on this machine is not over yet, so no other was started.",
                run.key()
            ),
        )),
        None => Ok(()),
    }
}

/// Whether a run of `item` may begin here under `key`, beside the runs that a newer yw wrote down
/// here. Nobody can tell whether one of them is over, so each stands in the way of its item.
///
/// # Errors
/// The refusal that names the run in the way and what it needs.
pub(super) fn may_begin_beside(
    newer: &[NewerRun],
    key: &RunKey,
    item: ItemId,
) -> Result<(), Failure> {
    let in_the_way = newer
        .iter()
        .find(|newer| newer.run == *key || newer.item == item);
    in_the_way.map_or(Ok(()), |newer| Err(newer.refusal()))
}

/// An order this process carries out, for as long as it lives.
#[derive(Debug)]
pub(super) struct Carrying {
    dir: OrderDir,
    wanted: Wanted,
    /// Kept here too: the order is cleared away once its word was read.
    said: Cell<bool>,
    /// Why the work is about to end, in words better than those it ends with.
    because: RefCell<Option<Refusal>>,
    _hold: Hold,
}

impl Carrying {
    /// Takes the order at `path` on; none when another process has it, or its word is said.
    ///
    /// # Errors
    /// A [`Failure`] when there is no order there.
    pub(super) fn begin(path: &Path) -> Result<Option<Self>, Failure> {
        let dir = OrderDir {
            path: path.to_owned(),
        };
        let unreadable = || {
            Failure::config(
                "no_run_order",
                "There is no order here to carry out; yw run listen starts this command itself.",
            )
        };
        let hold = dir.hold().map_err(|error| {
            tracing::debug!(%error, "the order could not be held");
            unreadable()
        })?;
        let Some(hold) = hold else {
            return Ok(None);
        };
        // In this order: an order that was answered for is cleared away before its word is.
        if dir.path.join(WORD).exists() {
            return Ok(None);
        }
        let wanted = dir.kept().ok_or_else(unreadable)?.wanted;
        Ok(Some(Self {
            dir,
            wanted,
            said: Cell::new(false),
            because: RefCell::default(),
            _hold: hold,
        }))
    }

    /// The run it is about.
    pub(super) fn run(&self) -> &RunKey {
        self.wanted.run()
    }

    /// Whether it is to begin a run, and not about one there is.
    pub(super) fn begins(&self) -> bool {
        match self.wanted {
            Wanted::Start { .. } => true,
            Wanted::Stop { .. } | Wanted::Resume { .. } | Wanted::BringInBase { .. } => false,
        }
    }

    /// Checks that an item which now `says` this says what it said to the member who asked for a run
    /// of it: the agent works by that text.
    ///
    /// # Errors
    /// The [`Failure`] the server refuses such a run with.
    pub(super) fn unchanged(&self, says: Option<&ItemDigest>) -> Result<(), Failure> {
        match &self.wanted {
            Wanted::Start { seen, .. } if says != Some(seen) => Err(Failure::refused(
                "run_item_changed",
                "The item changed after you read it for this run, so the run was not started; look at the item and ask again.",
            )),
            Wanted::Start { .. }
            | Wanted::Stop { .. }
            | Wanted::Resume { .. }
            | Wanted::BringInBase { .. } => Ok(()),
        }
    }

    /// Says that the order was carried out.
    pub(super) fn begun(&self) {
        self.say(&Word::Begun);
    }

    /// Says how an order to stop its run went: the process at the run may need longer to end it than
    /// it was waited for.
    pub(super) fn stopped(&self, is_stopped: bool) {
        if is_stopped {
            self.begun();
        } else {
            self.refused(format!(
                "Run {} was asked to stop and is not stopped yet; yw run status on that machine shows how it stands.",
                self.run()
            ));
        }
    }

    /// Says that it was not, and why. A word that was said stands.
    pub(super) fn refused(&self, refusal: impl Into<Refusal>) {
        self.say(&Word::refused(refusal));
    }

    /// Whether how it went is said.
    pub(super) fn is_said(&self) -> bool {
        self.said.get()
    }

    /// Notes why the work ends, for [`Self::why`].
    pub(super) fn because(&self, refusal: Refusal) {
        self.because.replace(Some(refusal));
    }

    /// Why the work ends, when that was noted.
    pub(super) fn why(&self) -> Option<Refusal> {
        self.because.borrow().clone()
    }

    fn say(&self, word: &Word) {
        if !self.said.replace(true)
            && let Err(error) = self.dir.say(word)
        {
            // Whoever listens finds the process gone and says what the run shows.
            tracing::debug!(%error, "how an order went could not be written");
        }
    }
}

/// Carries out the order at `path`: `work` does what it asks, and may say how that went. Otherwise
/// its end says it: a failure in one sentence, and an end without one that the order was carried
/// out. Does nothing when the order has a process or a word already.
///
/// # Errors
/// The failure of `work`; a [`Failure`] when there is no order there.
pub(super) async fn carry_out(
    path: &Path,
    ctx: &Context,
    work: impl AsyncFnOnce(&Carrying) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let Some(carrying) = Carrying::begin(path)? else {
        return Ok(());
    };
    let done = work(&carrying).await;
    match &done {
        Ok(()) => carrying.begun(),
        Err(failure) => carrying.refused(Refusal::of(failure, &places(ctx))),
    }
    done
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
