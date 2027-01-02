//! A call of a program that is plugged in whose request, answer and errors are kept.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use yw_extension::Asking;
use yw_extension_host::{Barred, Call, Called, Installed};
use yw_run::output::{OutputEnd, OutputNumber, OutputStream};

use crate::launch::private_record;
use crate::outputs::StageRecords;

/// What a call needs beside the program and its request.
pub(crate) struct Means<'a> {
    /// Where the files of the call are kept.
    pub(crate) records: &'a StageRecords,
    /// What a person calls the one who is called.
    pub(crate) name: &'a str,
    /// What the names of the files begin with that hold its answer and what else it prints.
    pub(crate) files: [&'a str; 2],
    /// Its whole environment.
    pub(crate) environment: &'a [(String, OsString)],
    /// The folders where the work is done.
    pub(crate) barred: &'a Barred,
    /// Whether the request is kept no longer than the program needs to open it.
    pub(crate) passes: bool,
    /// How long it may work.
    pub(crate) time: Duration,
    /// How long it has to end by itself after that.
    pub(crate) grace: Duration,
    /// Raised when a person stops it.
    pub(crate) stop: &'a AtomicBool,
}

/// What became of a call, and where all of it is.
pub(crate) struct Recorded<A> {
    pub(crate) called: Called<A>,
    pub(crate) answer: PathBuf,
    pub(crate) errors: PathBuf,
    /// The number of the answer among the records.
    pub(crate) number: OutputNumber,
    /// The number of what it printed beside that.
    pub(crate) errors_number: OutputNumber,
}

/// Has the `program` do what is in the `request`. `end_of` tells how that ended, for those who read what it
/// printed.
///
/// # Errors
/// The files of the call cannot be made. The program was not started.
pub(crate) fn ask_recorded<R: Asking>(
    program: &Installed,
    request: &R,
    means: &Means<'_>,
    end_of: impl FnOnce(&Called<R::Answer>) -> OutputEnd,
) -> io::Result<Recorded<R::Answer>> {
    let records = means.records;
    let [answer, errors] = means.files;
    let answer = records.begin(means.name, OutputStream::Out, answer)?;
    let errors = records.begin(means.name, OutputStream::Err, errors)?;
    let (number, errors_number) = (answer.number(), errors.number());
    let file = records.dir().join(format!("request-{}", number.get()));
    private_record(&file)?;
    let called = program.ask(
        &number.get().to_string(),
        request,
        Call {
            environment: means.environment,
            barred: means.barred,
            request: &file,
            passes: means.passes,
            answer: answer.path(),
            errors: errors.path(),
            time: means.time,
            grace: means.grace,
            stop: means.stop,
        },
    );
    if means.passes
        && let Err(error) = fs::remove_file(&file)
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error);
    }
    let (answered, printed) = (answer.path().to_owned(), errors.path().to_owned());
    let end = end_of(&called);
    for recording in [answer, errors] {
        recording.end(end);
    }
    Ok(Recorded {
        called,
        answer: answered,
        errors: printed,
        number,
        errors_number,
    })
}
