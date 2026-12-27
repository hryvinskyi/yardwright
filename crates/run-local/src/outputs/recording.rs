//! What the programs of a run print, written down while they work: the file of each, and its beginning
//! and its end on the list.

use std::fs::{self, File};
use std::io;
use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};

use time::OffsetDateTime;

use yw_run::output::{OutputEnd, OutputNumber, OutputStage, OutputStream};
use yw_run::step::StepLine;

use super::{Began, EndedOutput, LIST, Line, add, private_list, programs};
use crate::launch::private_record;
use crate::supervise::Ended;

/// Where one piece of a run's work keeps what its programs read and print.
#[derive(Debug)]
pub struct StageRecords {
    root: PathBuf,
    name: String,
    stage: OutputStage,
    round: u32,
}

impl StageRecords {
    /// Makes the directory `name` in `root`, the directory of the run's records, for work of the
    /// run's `round` at `stage`.
    ///
    /// # Errors
    /// The directory cannot be made.
    pub fn make(root: &Path, name: String, stage: OutputStage, round: u32) -> io::Result<Self> {
        let records = Self {
            root: root.to_owned(),
            name,
            stage,
            round,
        };
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(records.dir())?;
        Ok(records)
    }

    /// The directory.
    pub fn dir(&self) -> PathBuf {
        self.root.join(&self.name)
    }

    /// The directory of all the run's records.
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// Makes the file that `program` is about to print to, whose name begins with `kind`, and puts it
    /// on the list.
    ///
    /// # Errors
    /// The file cannot be made or the list cannot be written.
    pub(crate) fn begin(
        &self,
        program: &str,
        stream: OutputStream,
        kind: &str,
    ) -> io::Result<Recording> {
        let program = StepLine::of(program)
            .ok_or_else(|| io::Error::other("a program without a name was to be started"))?;
        let list = self.root.join(LIST);
        // Held until the number is on the list, so that no other process gives it too.
        let mut held = private_list(&list)?;
        held.lock()?;
        let numbers = programs(&mut held)?.into_iter();
        let last = numbers.map(|one| one.began.number).max();
        let number = last.map_or(OutputNumber::FIRST, OutputNumber::next);
        let file = Path::new(&self.name).join(format!("{kind}-{}", number.get()));
        let path = self.root.join(&file);
        let output = private_record(&path)?;
        let began = Line::Began(Began {
            number,
            program,
            stage: self.stage,
            round: self.round,
            stream,
            file,
            at: OffsetDateTime::now_utc(),
        });
        add(&mut held, &began)?;
        Ok(Recording {
            list,
            number,
            path,
            file: output,
            has_ended: false,
        })
    }
}

/// The file a program prints to while it works. One that is dropped without an end was not seen to
/// end.
#[derive(Debug)]
pub(crate) struct Recording {
    list: PathBuf,
    number: OutputNumber,
    path: PathBuf,
    file: File,
    has_ended: bool,
}

impl Recording {
    /// Its number.
    pub(crate) fn number(&self) -> OutputNumber {
        self.number
    }

    /// Where it is.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// The file for the program to print to.
    ///
    /// # Errors
    /// The system gives no other handle of it.
    pub(crate) fn file(&self) -> io::Result<File> {
        self.file.try_clone()
    }

    /// Puts on the list how the program ended.
    pub(crate) fn end(mut self, end: OutputEnd) {
        self.write_down(end);
    }

    /// An end that cannot be written down is not known later, and stops no work.
    fn write_down(&mut self, end: OutputEnd) {
        self.has_ended = true;
        let ended = Line::Ended(EndedOutput {
            number: self.number,
            end,
            at: OffsetDateTime::now_utc(),
        });
        let written = private_list(&self.list).and_then(|mut list| {
            list.lock()?;
            add(&mut list, &ended)
        });
        if let Err(error) = written {
            tracing::debug!(%error, "how a program ended could not be written down");
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        if !self.has_ended {
            self.write_down(OutputEnd::Unknown);
        }
    }
}

/// How a program that `ended` did.
pub(crate) fn end_of(ended: &Ended) -> OutputEnd {
    match ended {
        Ended::Exited(status) if status.success() => OutputEnd::Passed,
        Ended::Exited(_) => OutputEnd::Failed,
        Ended::OutOfTime => OutputEnd::OutOfTime,
        Ended::Stopped => OutputEnd::Stopped,
    }
}
