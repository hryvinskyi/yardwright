//! The files projects travel in, as tests see them: no file is written, but the ones that would
//! stand are known by their paths.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;

use yw_domain::ids::ProjectId;

use super::MemoryStore;
use crate::ports::{
    ArchiveError, ArrivalTx, ArrivingProject, DepartingProject, ProjectArchives, Store, StoreError,
    StoreResult, Written,
};
use crate::records::ProjectRecord;

/// The size every finished file of [`FakeArchives`] is said to have.
const FILE_BYTES: u64 = 4096;

/// A step of [`FakeArchives`] a test can make fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ArchiveStep {
    /// Starting a new file.
    Create,
    /// Writing the project into it.
    Write,
    /// Giving it its name.
    Finish,
    /// Opening an export.
    Open,
}

/// One thing [`FakeArchives`] was asked, whether it did it or failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveCall {
    /// To start a file that will stand here.
    Create(PathBuf),
    /// To write this project into the file started.
    Write(ProjectId),
    /// To give the file started for this path its name.
    Finish(PathBuf),
    /// To open the export here.
    Open(PathBuf),
    /// To let go of the export opened from here.
    Close(PathBuf),
}

/// What a test has happen during a step.
type Meanwhile = Pin<Box<dyn Future<Output = ()> + Send>>;

#[derive(Default)]
struct Script {
    calls: Vec<ArchiveCall>,
    standing: BTreeSet<PathBuf>,
    arrivals: BTreeMap<PathBuf, (Arc<MemoryStore>, ProjectId)>,
    failures: BTreeMap<ArchiveStep, ArchiveError>,
    meanwhile: BTreeMap<ArchiveStep, Meanwhile>,
}

/// The archives over the store of one server, which an export reads and an import writes: it
/// remembers what it was asked and which files stand, fails a step when a test tells it to, and
/// opens the projects a test put into stores of their own.
pub struct FakeArchives {
    store: Arc<MemoryStore>,
    script: Arc<Mutex<Script>>,
}

impl fmt::Debug for FakeArchives {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeArchives")
            .field("calls", &self.calls())
            .field("files", &self.files())
            .finish_non_exhaustive()
    }
}

fn locked(script: &Mutex<Script>) -> MutexGuard<'_, Script> {
    script.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Notes the call, and answers the failure scripted for its step, if any; a failure is spent by
/// the call it fails.
fn asked(script: &Mutex<Script>, step: ArchiveStep, call: ArchiveCall) -> Result<(), ArchiveError> {
    let mut script = locked(script);
    script.calls.push(call);
    match script.failures.remove(&step) {
        Some(failure) => Err(failure),
        None => Ok(()),
    }
}

impl FakeArchives {
    /// The archives over `store`, with no file anywhere.
    pub fn new(store: Arc<MemoryStore>) -> Self {
        Self {
            store,
            script: Arc::default(),
        }
    }

    /// Puts an export at `at`: `project`, with the records `from` holds for it whenever it is read.
    pub fn arrives(&self, at: &Path, from: Arc<MemoryStore>, project: ProjectId) {
        let mut script = locked(&self.script);
        script.standing.insert(at.to_owned());
        script.arrivals.insert(at.to_owned(), (from, project));
    }

    /// Has some other file stand at `at`.
    pub fn stands(&self, at: &Path) {
        locked(&self.script).standing.insert(at.to_owned());
    }

    /// Makes the next `step` fail with `failure`.
    pub fn fail(&self, step: ArchiveStep, failure: ArchiveError) {
        locked(&self.script).failures.insert(step, failure);
    }

    /// Has `happens` run to its end while the next project is written, before the write succeeds
    /// or fails.
    pub fn while_writing(&self, happens: impl Future<Output = ()> + Send + 'static) {
        self.during(ArchiveStep::Write, Box::pin(happens));
    }

    /// Has `happens` run to its end while the next file is given its name, before that succeeds
    /// or fails.
    pub fn while_finishing(&self, happens: impl Future<Output = ()> + Send + 'static) {
        self.during(ArchiveStep::Finish, Box::pin(happens));
    }

    fn during(&self, step: ArchiveStep, happens: Meanwhile) {
        locked(&self.script).meanwhile.insert(step, happens);
    }

    /// Everything it was asked, oldest first.
    pub fn calls(&self) -> Vec<ArchiveCall> {
        locked(&self.script).calls.clone()
    }

    /// The path of every file that stands: the ones a test put there and the finished exports. A
    /// file started and not finished is not among them.
    pub fn files(&self) -> Vec<PathBuf> {
        locked(&self.script).standing.iter().cloned().collect()
    }
}

#[async_trait]
impl ProjectArchives for FakeArchives {
    async fn create(&self, to: &Path) -> Result<Box<dyn DepartingProject>, ArchiveError> {
        let call = ArchiveCall::Create(to.to_owned());
        asked(&self.script, ArchiveStep::Create, call)?;
        if locked(&self.script).standing.contains(to) {
            return Err(ArchiveError::TargetExists(to.to_owned()));
        }
        Ok(Box::new(FakeDeparture {
            to: to.to_owned(),
            script: self.script.clone(),
        }))
    }

    async fn open(&self, from: &Path) -> Result<Box<dyn ArrivingProject>, ArchiveError> {
        let call = ArchiveCall::Open(from.to_owned());
        asked(&self.script, ArchiveStep::Open, call)?;
        let (exported, id) = {
            let script = locked(&self.script);
            match script.arrivals.get(from) {
                Some((exported, id)) => (exported.clone(), *id),
                None if script.standing.contains(from) => {
                    return Err(ArchiveError::NotAnExport(from.to_owned()));
                }
                None => return Err(ArchiveError::NoFile(from.to_owned())),
            }
        };
        let failed = |error: StoreError| ArchiveError::Store(from.to_owned(), error);
        let mut read = exported.read().await.map_err(failed)?;
        let project = read
            .project(id)
            .await
            .map_err(failed)?
            .ok_or_else(|| ArchiveError::NotAnExport(from.to_owned()))?;
        Ok(Box::new(FakeArrival {
            at: from.to_owned(),
            project: ProjectRecord {
                moved: None,
                ends: None,
                ..project
            },
            exported,
            store: self.store.clone(),
            script: self.script.clone(),
        }))
    }
}

/// A file started by [`FakeArchives`].
struct FakeDeparture {
    to: PathBuf,
    script: Arc<Mutex<Script>>,
}

impl FakeDeparture {
    /// Runs what a test has happen during this step, if anything.
    async fn meanwhile(&self, step: ArchiveStep) {
        let happens = locked(&self.script).meanwhile.remove(&step);
        if let Some(happens) = happens {
            happens.await;
        }
    }
}

#[async_trait]
impl DepartingProject for FakeDeparture {
    async fn write(&mut self, project: ProjectId) -> Result<(), ArchiveError> {
        self.meanwhile(ArchiveStep::Write).await;
        let call = ArchiveCall::Write(project);
        asked(&self.script, ArchiveStep::Write, call)
    }

    async fn finish(self: Box<Self>) -> Result<Written, ArchiveError> {
        self.meanwhile(ArchiveStep::Finish).await;
        let call = ArchiveCall::Finish(self.to.clone());
        asked(&self.script, ArchiveStep::Finish, call)?;
        if locked(&self.script).standing.insert(self.to.clone()) {
            Ok(Written { bytes: FILE_BYTES })
        } else {
            Err(ArchiveError::TargetExists(self.to.clone()))
        }
    }
}

/// An export opened by [`FakeArchives`].
struct FakeArrival {
    at: PathBuf,
    project: ProjectRecord,
    exported: Arc<MemoryStore>,
    store: Arc<MemoryStore>,
    script: Arc<Mutex<Script>>,
}

#[async_trait]
impl ArrivingProject for FakeArrival {
    fn project(&self) -> &ProjectRecord {
        &self.project
    }

    async fn begin(&self) -> StoreResult<Box<dyn ArrivalTx>> {
        Ok(self
            .store
            .begin_arrival(&self.exported, self.project.id)
            .await)
    }

    /// Waits for the transactions still open, as closing the real file does: the store runs one
    /// that writes at a time, so none is open once another could start.
    async fn close(self: Box<Self>) {
        drop(self.store.begin().await);
        let call = ArchiveCall::Close(self.at.clone());
        locked(&self.script).calls.push(call);
    }
}

#[cfg(test)]
mod tests;
