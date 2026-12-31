//! The runs that are written down on this machine, and the program that works on them.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use yw_client::private_file::Principal;
use yw_run::RunKey;

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::decide::Standing;

/// The project's runs on this machine.
#[derive(Debug, Clone)]
pub(super) struct Runs {
    dir: PathBuf,
    principal: Principal,
    program: PathBuf,
}

impl Runs {
    /// The runs in `dir`, which `program` works on.
    pub fn new(dir: PathBuf, principal: Principal, program: PathBuf) -> Self {
        Self {
            dir,
            principal,
            program,
        }
    }

    /// The journal of each.
    pub fn all(&self) -> Vec<Journal> {
        Journal::all(&self.dir, &self.principal)
    }

    /// The journal of `run`.
    pub fn journal(&self, run: &RunKey) -> Journal {
        Journal::of(&self.dir, run, self.principal.clone())
    }

    /// What is written of `run`; none when that cannot be read.
    pub fn record(&self, run: &RunKey) -> Option<Record> {
        written(&self.journal(run))
    }

    /// `yw run`, begun as [`Self::yw`] is.
    ///
    /// # Errors
    /// The file system's failure.
    pub fn command(&self, from: &Path, output: File) -> io::Result<Command> {
        let mut command = self.yw(from, output)?;
        command.arg("run");
        Ok(command)
    }

    /// The program without what it is to do, begun in `from` in a process group of its own, so that it
    /// goes on when the listener ends. Nothing is asked of it, and what it prints goes to `output`.
    ///
    /// # Errors
    /// The file system's failure.
    pub fn yw(&self, from: &Path, output: File) -> io::Result<Command> {
        use std::os::unix::process::CommandExt as _;
        let mut command = Command::new(&self.program);
        command
            .current_dir(from)
            .stdin(Stdio::null())
            .stderr(output.try_clone()?)
            .stdout(output)
            .process_group(0);
        Ok(command)
    }
}

/// What a journal holds; none when it cannot be read.
pub(in super::super) fn written(journal: &Journal) -> Option<Record> {
    let read = journal.read().inspect_err(|error| {
        tracing::debug!(%error, run = %journal.key(), "a run could not be read");
    });
    read.ok()
}

/// How a run stands by what is written of it.
pub(in super::super) fn standing(record: Option<&Record>) -> Standing {
    let Some(record) = record else {
        return Standing::Unreadable;
    };
    match Standing::of(&record.progress.run) {
        Standing::Asks if !record.told => Standing::Unasked,
        // Its item is still to be handed over, which any process can go on with.
        Standing::Over if record.hands_over() => Standing::Works,
        standing @ (Standing::Works
        | Standing::HeldUp
        | Standing::Asks
        | Standing::Unasked
        | Standing::Waits
        | Standing::Over
        | Standing::Unreadable) => standing,
    }
}
