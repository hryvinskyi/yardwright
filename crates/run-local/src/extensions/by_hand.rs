//! Work that a person has an extension judge once, as a run would have it judged.

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs::{self, DirBuilder, File};
use std::io::{self, Read as _};
use std::os::unix::fs::DirBuilderExt as _;
use std::path::{self, Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use thiserror::Error;
use yw_domain::commit::CommitSha;
use yw_extension::{Asking, CheckAnswer, Settings, SettingsRefused};
use yw_extension_host::{Barred, Call, Called, Installed};
use yw_supervise::CaptureError;

use super::asked::AskedAbout;
use super::file_list::{NAMES, list_files};
use crate::empty_place::EmptyPlace;
use crate::environment::{Environment, NO_RUN, Owner};
use crate::launch::{Agents, private_record};
use crate::trees::{AsItStands, TreeError, Trees};

/// How much of what an extension printed beside its answer is told, in bytes.
const TOLD: u64 = 64 * 1024;

/// The commit that a tree stands at.
#[derive(Debug)]
pub struct WorkByHand {
    stands: AsItStands,
    barred: Barred,
}

/// How a person has it judged.
pub struct CallByHand<'a> {
    /// What the check is called.
    pub check: &'a str,
    /// What it is set to.
    pub settings: &'a Settings,
    /// How long the extension may work.
    pub time: Duration,
    /// The folder in which the request, the list of the files, the answer and the errors stay. It is
    /// empty or not there yet. With none, they are gone after the call.
    pub keep: Option<&'a Path>,
    /// The variables of the terminal.
    pub terminal: &'a (dyn Fn(&str) -> Option<OsString> + Sync),
    /// Raised when the person stops it.
    pub stop: &'a AtomicBool,
}

/// What an extension meets when a person calls it, beside the work. It is as in a run, and no run is there.
#[derive(Debug)]
pub struct SurroundingsByHand {
    /// Its environment.
    pub environment: Vec<(String, OsString)>,
    /// What it is told of the work beside where it lies.
    pub context: BTreeMap<String, String>,
    /// How long it has to end by itself when its time is up, or when it is stopped.
    pub grace: Duration,
}

impl SurroundingsByHand {
    /// Those on this `terminal`, of whose variables an extension gets the `named` ones beside what every one
    /// gets, for work in this `project`.
    pub fn of(
        terminal: &(dyn Fn(&str) -> Option<OsString> + Sync),
        named: &[String],
        project: &str,
    ) -> Self {
        Self {
            environment: environment_of(terminal, named),
            context: context_of(project),
            grace: Agents::GRACE,
        }
    }
}

/// What came of it.
#[derive(Debug)]
pub struct JudgedByHand {
    /// How the call ended.
    pub called: Called<CheckAnswer>,
    /// The beginning of what the extension printed beside its answer.
    pub errors: String,
    /// Whether git says that the work is still as it was before.
    pub is_unchanged: bool,
}

/// Why it is not asked.
#[derive(Debug, Error)]
pub enum NotCalled {
    /// Git does not say what the work is.
    #[error("the work could not be looked at: {0}")]
    Work(#[from] TreeError),
    /// There is no commit to judge.
    #[error("the repository has no commit yet, and an extension judges a commit")]
    NoCommit,
    /// The tree is not what its commit says.
    #[error("an extension judges a commit, and this is changed and not committed: {0}")]
    NotCommitted(String),
    /// Nobody can tell whether it is.
    #[error("an extension judges a commit, and nothing says that this is one: {0}")]
    Overlooked(String),
    /// The extension does not take the settings.
    #[error("the extension does not take these settings: {0}")]
    Settings(#[from] SettingsRefused),
    /// The terminal has nothing to give.
    #[error(
        "the extension asks for the variable {0}, and this terminal has none or an empty one; export it \
         here first"
    )]
    NotExported(String),
    /// What is to stay would lie in the work.
    #[error("{} lies where the work is done; name a folder outside", .0.display())]
    KeptWithTheWork(PathBuf),
    /// The files of the call would lie in the work for as long as it takes.
    #[error(
        "{}, where temporary files go, lies where the work is done; set TMPDIR to a folder outside",
        .0.display()
    )]
    PassingWithTheWork(PathBuf),
    /// Something else is there already.
    #[error("{} is not empty; name an empty folder or a new one", .0.display())]
    KeptBefore(PathBuf),
    /// The files of the call could not be made.
    #[error("the call could not be prepared: {0}")]
    Unprepared(#[from] CaptureError),
}

impl From<io::Error> for NotCalled {
    fn from(error: io::Error) -> Self {
        Self::Unprepared(error.into())
    }
}

impl WorkByHand {
    /// The commit that the tree of `folder` stands at.
    ///
    /// # Errors
    /// [`NotCalled`] when there is none, or the tree is not as it says.
    pub fn at(folder: &Path) -> Result<Self, NotCalled> {
        let stands = AsItStands::of(folder)?.ok_or(NotCalled::NoCommit)?;
        if let Some(changed) = stands.changed() {
            return Err(NotCalled::NotCommitted(changed));
        }
        if let Some(why) = stands.overlooked() {
            return Err(NotCalled::Overlooked(why));
        }
        let places = Trees::new(&stands.top, &stands.top).places_of_work()?;
        let barred = Barred::of(places)?;
        Ok(Self { stands, barred })
    }

    /// The commit.
    pub const fn commit(&self) -> &CommitSha {
        &self.stands.commit
    }

    /// The folders where the work is done.
    pub const fn barred(&self) -> &Barred {
        &self.barred
    }

    /// The first of the files in the tree that are no part of the commit since git does not know them, and
    /// how many more there are.
    pub fn new_files(&self) -> Option<String> {
        self.stands.new_files()
    }

    /// Has `installed` judge the work.
    ///
    /// # Errors
    /// [`NotCalled`] with what was in the way. It was not asked.
    pub fn judge(
        &self,
        installed: &Installed,
        by: &CallByHand<'_>,
    ) -> Result<JudgedByHand, NotCalled> {
        installed.settings().accept(by.settings)?;
        has_variables(by.terminal, installed)?;
        let place = match by.keep {
            Some(folder) => Place::Kept(self.empty(folder)?),
            None => Place::Passing(passing_place(&self.barred)?),
        };
        let (called, errors) = match self.call(installed, by, place.path()) {
            Ok(told) => told,
            // That can be before the extension was asked: git names the files of the commit first.
            Err(CaptureError::OutOfTime) => (Called::OutOfTime, String::new()),
            Err(CaptureError::Stopped) => (Called::Stopped, String::new()),
            Err(error @ (CaptureError::Io(_) | CaptureError::TooLarge)) => return Err(error.into()),
        };
        Ok(JudgedByHand {
            called,
            errors,
            is_unchanged: AsItStands::of(&self.stands.top)
                .is_ok_and(|now| now.as_ref() == Some(&self.stands)),
        })
    }

    /// Where the `folder` is, which is there and empty now.
    fn empty(&self, folder: &Path) -> Result<PathBuf, NotCalled> {
        let folder = path::absolute(folder)?;
        if self.barred.would_hold(&folder)? {
            return Err(NotCalled::KeptWithTheWork(folder));
        }
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&folder)?;
        if fs::read_dir(&folder)?.next().is_some() {
            return Err(NotCalled::KeptBefore(folder));
        }
        // An extension is told whole paths without links, as it is in a run.
        Ok(folder.canonicalize()?)
    }

    /// How the call ended whose files are in `folder`, and what was printed beside the answer.
    fn call(
        &self,
        installed: &Installed,
        by: &CallByHand<'_>,
        folder: &Path,
    ) -> Result<(Called<CheckAnswer>, String), CaptureError> {
        let deadline = Instant::now() + by.time;
        let (tree, commit) = (&self.stands.top, &self.stands.commit);
        // A module is let into the folder of the list, and has nothing to look for among the other files.
        let files = folder.join("files");
        DirBuilder::new().mode(0o700).create(&files)?;
        let files = files.join(NAMES);
        list_files(tree, commit, &files, deadline, by.stop)?;
        let project = tree.file_name().unwrap_or_default().to_string_lossy();
        let context = context_of(&project);
        let asked = AskedAbout {
            check: by.check,
            settings: by.settings,
            tree,
            commit,
            files: &files,
            context: &context,
        };
        let left = deadline.saturating_duration_since(Instant::now());
        let call = OneCall {
            barred: &self.barred,
            folder,
            terminal: by.terminal,
            time: left,
            stop: by.stop,
        };
        Ok(call.ask(installed, &asked.request(installed, left)?)?)
    }
}

/// That the terminal has each variable that `installed` asks for.
pub(super) fn has_variables(
    terminal: &(dyn Fn(&str) -> Option<OsString> + Sync),
    installed: &Installed,
) -> Result<(), NotCalled> {
    let is_missing = |name: &&String| terminal(name).is_none_or(|value| value.is_empty());
    match installed.variables().iter().find(is_missing) {
        Some(missing) => Err(NotCalled::NotExported(missing.clone())),
        None => Ok(()),
    }
}

/// A folder outside the `barred` ones that is gone after a call.
pub(super) fn passing_place(barred: &Barred) -> Result<EmptyPlace, NotCalled> {
    let temporary = path::absolute(env::temp_dir())?;
    if barred.would_hold(&temporary)? {
        return Err(NotCalled::PassingWithTheWork(temporary));
    }
    Ok(EmptyPlace::make(&temporary, "yw-extension-call")?)
}

/// One call, whatever is asked.
pub(super) struct OneCall<'a> {
    pub(super) barred: &'a Barred,
    /// Where the files of the call go.
    pub(super) folder: &'a Path,
    pub(super) terminal: &'a (dyn Fn(&str) -> Option<OsString> + Sync),
    pub(super) time: Duration,
    pub(super) stop: &'a AtomicBool,
}

impl OneCall<'_> {
    /// How the call of `installed` with this `request` ended, and what was printed beside the answer.
    pub(super) fn ask<R: Asking>(
        &self,
        installed: &Installed,
        request: &R,
    ) -> io::Result<(Called<R::Answer>, String)> {
        let [asked, answer, errors] =
            ["request", "answer", "errors"].map(|name| self.folder.join(name));
        for file in [&asked, &answer, &errors] {
            private_record(file)?;
        }
        let variables: Vec<String> = installed.variables().iter().cloned().collect();
        let called = installed.ask(
            "1",
            request,
            Call {
                environment: &environment_of(self.terminal, &variables),
                barred: self.barred,
                request: &asked,
                passes: false,
                answer: &answer,
                errors: &errors,
                time: self.time,
                grace: Agents::GRACE,
                stop: self.stop,
            },
        );
        let mut printed = Vec::new();
        File::open(&errors)?.take(TOLD).read_to_end(&mut printed)?;
        Ok((called, String::from_utf8_lossy(&printed).into_owned()))
    }
}

/// The environment of an extension on this `terminal`, of whose variables it gets the `named` ones beside what
/// every one gets.
fn environment_of(
    terminal: &(dyn Fn(&str) -> Option<OsString> + Sync),
    named: &[String],
) -> Vec<(String, OsString)> {
    Environment::new(terminal, &[]).of_extension(Owner::NOBODY, named)
}

/// What an extension is told of work in this `project` beside where it lies.
fn context_of(project: &str) -> BTreeMap<String, String> {
    let context = [
        ("project", project),
        ("run", NO_RUN),
        ("step", "check"),
        ("attempt", "1"),
    ];
    let context = context.map(|(name, value)| (name.to_owned(), value.to_owned()));
    BTreeMap::from(context)
}

/// Where the files of a call are.
enum Place {
    Kept(PathBuf),
    Passing(EmptyPlace),
}

impl Place {
    fn path(&self) -> &Path {
        match self {
            Self::Kept(folder) => folder,
            Self::Passing(place) => place.path(),
        }
    }
}
