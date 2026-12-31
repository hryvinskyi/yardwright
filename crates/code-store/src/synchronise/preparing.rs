//! Reading files and making their facts, several at one time.

use std::any::Any;
use std::collections::VecDeque;
use std::num::NonZero;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread;

use yw_code_model::digest::Digest;
use yw_code_model::facts::GrammarVersion;

use super::Task;
use crate::error::StoreError;
use crate::facts::Encoded;
use crate::report::Reason;
use crate::source::ListedFile;

/// How many files are worked on at one time. More threads would wait for the one that writes.
const MOST_THREADS: usize = 8;

/// How many files that are ready wait for the one that writes, so that the memory for them does not
/// grow with the repository.
const MOST_WAITING: usize = 32;

/// The stack of each thread. A reader of deep texts gets as much as on the first thread of a program.
const STACK: usize = 8 * 1024 * 1024;

/// A file that has to be read.
pub(super) struct Job<'a> {
    pub(super) listed: &'a ListedFile,
    pub(super) grammar: &'a GrammarVersion,
    /// Why its facts are made if they are not known.
    pub(super) reason: Reason,
    /// The contents that were parsed before, each with its facts.
    pub(super) parsed: Vec<(Digest, i64)>,
    /// The content that the base has at the path, with the facts it names.
    pub(super) lent: Option<(Digest, i64)>,
}

/// A file that was read.
pub(super) struct Prepared {
    pub(super) content: Digest,
    pub(super) size: u64,
    pub(super) facts: Found,
}

/// Where the facts of a file come from.
pub(super) enum Found {
    /// This store saw them made of the same content.
    Parsed(i64),
    /// The base names them.
    Lent(i64),
    /// They were made just now.
    Made(Box<Encoded>),
}

impl Prepared {
    /// About how much memory it takes.
    fn weight(&self) -> usize {
        match &self.facts {
            Found::Parsed(_) | Found::Lent(_) => 0,
            Found::Made(facts) => facts.length,
        }
    }
}

/// A file by its place among the jobs, or why it could not be read.
type Done = (usize, Result<Prepared, StoreError>);

/// Files as they become ready, in no particular order.
pub(super) struct Files {
    done: Receiver<Done>,
    /// Those that were fetched before anybody asked for them.
    fetched: VecDeque<(usize, Prepared)>,
}

impl Files {
    /// Waits until all files are ready or those that are take up about `most` bytes, and says whether
    /// it is all of them.
    ///
    /// # Errors
    /// As [`Files::next`].
    pub(super) fn fetch(&mut self, most: usize) -> Result<bool, StoreError> {
        let mut weight = 0;
        while weight < most {
            let Some((job, file)) = self.receive()? else {
                return Ok(true);
            };
            weight += file.weight();
            self.fetched.push_back((job, file));
        }
        Ok(false)
    }

    /// The next file with its place among the jobs; none when there are no more.
    ///
    /// # Errors
    /// Why the first file that failed could not be read. The first is told by its place, so that it is
    /// the same one whichever thread was faster.
    pub(super) fn next(&mut self) -> Result<Option<(usize, Prepared)>, StoreError> {
        match self.fetched.pop_front() {
            Some(file) => Ok(Some(file)),
            None => self.receive(),
        }
    }

    fn receive(&mut self) -> Result<Option<(usize, Prepared)>, StoreError> {
        let Ok((job, done)) = self.done.recv() else {
            return Ok(None);
        };
        let mut first = match done {
            Ok(file) => return Ok(Some((job, file))),
            Err(error) => (job, error),
        };
        // Jobs are taken in their order, so all before this one are done or in work.
        for (job, done) in &self.done {
            if let Err(error) = done
                && job < first.0
            {
                first = (job, error);
            }
        }
        Err(first.1)
    }
}

/// Reads the files of all jobs on threads of their own while `write` takes them. The threads have
/// ended when this returns; an error, of a file or of `write`, ends them early.
pub(super) fn prepare_all<T>(
    task: &Task<'_>,
    jobs: &[Job<'_>],
    write: impl FnOnce(&mut Files) -> Result<T, StoreError>,
) -> Result<T, StoreError> {
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let work = |ready: &SyncSender<Done>| {
        while !failed.load(Ordering::Relaxed) {
            let place = next.fetch_add(1, Ordering::Relaxed);
            let Some(job) = jobs.get(place) else { break };
            let done = prepare(task, job);
            if done.is_err() {
                failed.store(true, Ordering::Relaxed);
            }
            if ready.send((place, done)).is_err() {
                break;
            }
        }
    };
    thread::scope(|scope| {
        let (ready, done) = sync_channel(MOST_WAITING);
        // Two at least: one file that takes long does not hold up all others.
        let threads = thread::available_parallelism().map_or(2, NonZero::get);
        for thread in 0..threads.clamp(2, MOST_THREADS).min(jobs.len()) {
            let ready = ready.clone();
            let started = thread::Builder::new()
                .stack_size(STACK)
                .spawn_scoped(scope, move || work(&ready));
            match started {
                Ok(_) => {}
                // Those that did start do all of the work.
                Err(_) if thread > 0 => break,
                Err(error) => return Err(StoreError::Source(error.into())),
            }
        }
        drop(ready);
        let mut files = Files {
            done,
            fetched: VecDeque::new(),
        };
        write(&mut files)
    })
}

/// Reads one file, and makes its facts if they are not known.
fn prepare(task: &Task<'_>, job: &Job<'_>) -> Result<Prepared, StoreError> {
    let made = catch_unwind(AssertUnwindSafe(|| {
        let bytes = task.order.source.read(job.listed)?;
        let content = Digest::of(&bytes);
        let facts = match job.known(content) {
            Some(known) => known,
            None => Found::Made(Box::new(extract(task, job, &bytes)?)),
        };
        Ok(Prepared {
            content,
            size: u64::try_from(bytes.len()).unwrap_or(u64::MAX),
            facts,
        })
    }));
    made.unwrap_or_else(|panic| {
        Err(StoreError::Extract {
            path: job.listed.path.clone(),
            cause: format!("a panic: {}", words_of(&*panic)).into(),
        })
    })
}

fn extract(task: &Task<'_>, job: &Job<'_>, bytes: &[u8]) -> Result<Encoded, StoreError> {
    let ListedFile { path, language, .. } = job.listed;
    let refused = |cause| StoreError::Extract {
        path: path.clone(),
        cause,
    };
    let extractor = task.order.extractor;
    let facts = extractor.extract(path, language, bytes).map_err(refused)?;
    facts.check().map_err(|cause| StoreError::Facts {
        path: path.clone(),
        cause,
    })?;
    Encoded::of(&facts).map_err(refused)
}

/// What a panic says, if it says something.
fn words_of(panic: &(dyn Any + Send)) -> &str {
    let text = panic.downcast_ref::<String>().map(String::as_str);
    text.or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap_or("it says nothing")
}

impl Job<'_> {
    /// Whether a file that was read for this job is what a later one asks for. What more of the path was
    /// parsed meanwhile changes nothing.
    pub(super) fn serves(&self, later: &Self) -> bool {
        self.listed == later.listed
            && self.reason == later.reason
            && self.lent == later.lent
            && self.parsed.iter().all(|known| later.parsed.contains(known))
    }

    /// The facts of a content, if they need not be made.
    fn known(&self, content: Digest) -> Option<Found> {
        let mut parsed = self.parsed.iter();
        let parsed = parsed.find(|(known, _)| *known == content);
        let lent = self.lent.filter(|(known, _)| *known == content);
        parsed
            .map(|(_, facts)| Found::Parsed(*facts))
            .or(lent.map(|(_, facts)| Found::Lent(facts)))
    }
}
