//! The outputs of a run on this machine: a file for each program that was started, never written
//! over by the next one, and the list that names them.
//!
//! The list is a file of its own beside them, one line for each beginning and each end. Whoever asks
//! for an output names its number, and the list says which file that is.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Seek as _, SeekFrom, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use nix::libc::{O_NOFOLLOW, O_NONBLOCK};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_run::output::{
    OutputEnd, OutputNumber, OutputPart, OutputPlace, OutputStage, OutputStream, RunOutput,
    WantedOutput,
};
use yw_run::step::StepLine;

use crate::launch::private_record;
use crate::supervise::Ended;

/// The name of the list.
const LIST: &str = "outputs";

/// A line of the list.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Line {
    Began(Began),
    Ended(EndedOutput),
    Deleted(DeletedOutput),
}

/// A program was started.
#[derive(Serialize, Deserialize)]
struct Began {
    number: OutputNumber,
    program: StepLine,
    stage: OutputStage,
    round: u32,
    stream: OutputStream,
    /// Its file, from the directory the list is in.
    file: PathBuf,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
}

/// It ended.
#[derive(Serialize, Deserialize)]
struct EndedOutput {
    number: OutputNumber,
    end: OutputEnd,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
}

/// What it printed is deleted.
#[derive(Serialize, Deserialize)]
struct DeletedOutput {
    number: OutputNumber,
    /// How much that was, in bytes.
    size: u64,
}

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

/// The outputs in a run's records, to be read.
#[derive(Debug)]
pub struct Outputs {
    root: PathBuf,
}

impl Outputs {
    /// Those in `records`, the directory of a run's records.
    pub fn of(records: &Path) -> Self {
        Self {
            root: records.to_owned(),
        }
    }

    /// Whoever takes over what is done at the stages `of` says here first that nobody saw those
    /// programs end that an earlier process left without an end: none of them is the new one's.
    ///
    /// # Errors
    /// The list cannot be read or added to.
    pub fn end_unseen(&self, of: impl Fn(OutputStage) -> bool) -> io::Result<()> {
        let list = self.root.join(LIST);
        if !list.exists() {
            return Ok(());
        }
        let mut list = private_list(&list)?;
        list.lock()?;
        let unended = programs(&mut list)?
            .into_iter()
            .filter(|one| one.ended.is_none() && of(one.began.stage));
        for one in unended {
            let ended = Line::Ended(EndedOutput {
                number: one.began.number,
                end: OutputEnd::Unknown,
                at: OffsetDateTime::now_utc(),
            });
            add(&mut list, &ended)?;
        }
        Ok(())
    }

    /// When the last of the programs began or ended, whether or not what they printed is still there;
    /// `None` when the list names none.
    ///
    /// # Errors
    /// The list cannot be read.
    pub(crate) fn last_moment(&self) -> io::Result<Option<OffsetDateTime>> {
        Ok(last_moment(&self.listed()?))
    }

    /// Deletes what the programs printed once none of them began or ended for as long as `kept`. The
    /// list goes on naming them, with how much each printed.
    ///
    /// # Errors
    /// The list cannot be read or added to.
    pub fn delete_after(&self, kept: Duration, now: OffsetDateTime) -> io::Result<()> {
        let listed = self.listed()?;
        if last_moment(&listed).is_none_or(|last| now - last < kept) {
            return Ok(());
        }
        let there: Vec<_> = listed
            .iter()
            .filter_map(|one| Some((one.began.number, self.file_of(&one.began)?)))
            .filter_map(|(number, file)| Some((number, size_of(&file)?, file)))
            .collect();
        if there.is_empty() {
            return Ok(());
        }
        let mut list = private_list(&self.root.join(LIST))?;
        list.lock()?;
        for (number, size, file) in there {
            // Said first: a file that is still there is told by itself.
            add(&mut list, &Line::Deleted(DeletedOutput { number, size }))?;
            if let Err(error) = fs::remove_file(file) {
                tracing::debug!(%error, "an old output could not be deleted");
            }
        }
        Ok(())
    }

    /// The outputs that are told of. `is_at_work` says whether a process is still at what was started
    /// at a stage: without one nobody knows how a program ended whose end is not on the list. An
    /// error stream that nothing was printed to is left out, unless it is the one `asked` for.
    ///
    /// # Errors
    /// The list cannot be read.
    pub fn told(
        &self,
        is_at_work: impl Fn(OutputStage) -> bool,
        asked: Option<OutputNumber>,
    ) -> io::Result<Vec<RunOutput>> {
        let mut outputs = Vec::new();
        for one in self.listed()? {
            let Listed {
                began,
                ended,
                deleted,
            } = one;
            let there = self.file_of(&began).and_then(|file| size_of(&file));
            let size = there
                .or(deleted.map(|deleted| deleted.size))
                .unwrap_or_default();
            let end = match &ended {
                Some(ended) => Some(ended.end),
                None if is_at_work(began.stage) => None,
                None => Some(OutputEnd::Unknown),
            };
            let says_nothing = began.stream == OutputStream::Err && size == 0 && end.is_some();
            if says_nothing && asked != Some(began.number) {
                continue;
            }
            outputs.push(RunOutput {
                number: began.number,
                program: began.program,
                stage: began.stage,
                round: began.round,
                stream: began.stream,
                size,
                is_kept: there.is_some(),
                began_at: began.at,
                ended_at: ended
                    .filter(|ended| ended.end != OutputEnd::Unknown)
                    .map(|ended| ended.at),
                end,
            });
        }
        Ok(outputs)
    }

    /// The part `wanted`; `None` when the list names no such output or its file is gone.
    ///
    /// # Errors
    /// The list or the file cannot be read.
    pub fn part(&self, wanted: WantedOutput) -> io::Result<Option<OutputPart>> {
        let Some((mut file, has_ended)) = self.found(wanted.number)? else {
            return Ok(None);
        };
        let size = file.metadata()?.len();
        let most = u64::try_from(OutputPart::MAX_BYTES).unwrap_or(u64::MAX);
        let (from, to) = match wanted.place {
            OutputPlace::End => (size.saturating_sub(most), size),
            OutputPlace::Before(place) => {
                let to = place.min(size);
                (to.saturating_sub(most), to)
            }
            OutputPlace::After(place) => {
                let from = place.min(size);
                (from, from.saturating_add(most).min(size))
            }
        };
        file.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        file.take(to - from).read_to_end(&mut bytes)?;
        let begins = match wanted.place {
            OutputPlace::End | OutputPlace::Before(_) if from > 0 => first_whole_line(&bytes),
            OutputPlace::End | OutputPlace::Before(_) | OutputPlace::After(_) => 0,
        };
        let ends = match wanted.place {
            // It ends where another part begins.
            OutputPlace::Before(_) => bytes.len(),
            OutputPlace::End | OutputPlace::After(_) if has_ended && to == size => bytes.len(),
            OutputPlace::End | OutputPlace::After(_) => bytes.len() - unfinished(&bytes),
        };
        let from = from + u64::try_from(begins).map_err(io::Error::other)?;
        let whole = bytes.get(begins..ends).unwrap_or_default();
        OutputPart::of(wanted.number, from, whole)
            .map(Some)
            .map_err(io::Error::other)
    }

    /// The file of an output, from its beginning; `None` when the list names no such output or its
    /// file is gone.
    ///
    /// # Errors
    /// The list or the file cannot be read.
    pub fn open(&self, number: OutputNumber) -> io::Result<Option<File>> {
        Ok(self.found(number)?.map(|(file, _)| file))
    }

    /// The file of an output, and whether its program has ended.
    fn found(&self, number: OutputNumber) -> io::Result<Option<(File, bool)>> {
        let mut listed = self.listed()?.into_iter();
        let Some(one) = listed.find(|one| one.began.number == number) else {
            return Ok(None);
        };
        let Some(file) = self.file_of(&one.began) else {
            return Ok(None);
        };
        // A link in the place of the file is not followed, and a pipe there is not waited for.
        let opened = OpenOptions::new()
            .read(true)
            .custom_flags(O_NOFOLLOW | O_NONBLOCK)
            .open(file);
        let file = match opened {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if file.metadata()?.is_file() {
            Ok(Some((file, one.ended.is_some())))
        } else {
            Ok(None)
        }
    }

    /// Where the file of an output is; none when its directory is not there or lies outside the
    /// records. The programs of a run can write to the list too.
    fn file_of(&self, began: &Began) -> Option<PathBuf> {
        let named = self.root.join(&began.file);
        let (dir, name) = (named.parent()?, named.file_name()?);
        let dir = fs::canonicalize(dir).ok()?;
        let is_inside = dir.starts_with(fs::canonicalize(&self.root).ok()?);
        is_inside.then(|| dir.join(name))
    }

    /// Every program on the list with its end, in the order of their numbers.
    fn listed(&self) -> io::Result<Vec<Listed>> {
        match File::open(self.root.join(LIST)) {
            Ok(mut list) => programs(&mut list),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }
}

/// How much is in the file of an output; none when that is not there, or is no file.
fn size_of(file: &Path) -> Option<u64> {
    let file = fs::symlink_metadata(file).ok()?;
    file.is_file().then_some(file.len())
}

/// A program on the list, with what the list says of it later.
struct Listed {
    began: Began,
    ended: Option<EndedOutput>,
    deleted: Option<DeletedOutput>,
}

/// When the last of these programs began or ended.
fn last_moment(listed: &[Listed]) -> Option<OffsetDateTime> {
    let moments = listed.iter().map(|one| {
        let ended = one.ended.as_ref();
        ended.map_or(one.began.at, |ended| ended.at)
    });
    moments.max()
}

/// Every program on a list, read from its beginning. A line that a process left unfinished says
/// nothing.
fn programs(list: &mut File) -> io::Result<Vec<Listed>> {
    let mut written = Vec::new();
    list.read_to_end(&mut written)?;
    let mut programs: Vec<Listed> = Vec::new();
    for line in written.split(|byte| *byte == b'\n') {
        match serde_json::from_slice(line) {
            Ok(Line::Began(began)) => programs.push(Listed {
                began,
                ended: None,
                deleted: None,
            }),
            Ok(Line::Ended(ended)) => {
                if let Some(one) = last_of(&mut programs, ended.number) {
                    one.ended = Some(ended);
                }
            }
            Ok(Line::Deleted(deleted)) => {
                if let Some(one) = last_of(&mut programs, deleted.number) {
                    one.deleted = Some(deleted);
                }
            }
            Err(_) => {}
        }
    }
    Ok(programs)
}

fn last_of(programs: &mut [Listed], number: OutputNumber) -> Option<&mut Listed> {
    let mut last = programs.iter_mut().rev();
    last.find(|one| one.began.number == number)
}

/// Adds a line to a list. One that a process left unfinished stays one, and no part of this one.
fn add(list: &mut File, line: &Line) -> io::Result<()> {
    let mut last = *b"\n";
    if list.metadata()?.len() > 0 {
        list.seek(SeekFrom::End(-1))?;
        list.read_exact(&mut last)?;
    }
    let gap = if last == *b"\n" { "" } else { "\n" };
    list.write_all(format!("{gap}{}\n", serde_json::to_string(line)?).as_bytes())
}

/// The list, to be read and added to.
fn private_list(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .mode(0o600)
        .open(path)
}

/// Where the first whole line of `bytes` begins; the first whole character when there is no other
/// line.
fn first_whole_line(bytes: &[u8]) -> usize {
    match bytes.iter().position(|byte| *byte == b'\n') {
        Some(end) if end + 1 < bytes.len() => end + 1,
        Some(_) | None => bytes
            .iter()
            .take(3)
            .take_while(|byte| (0x80..=0xbf).contains(*byte))
            .count(),
    }
}

/// How many bytes at the end begin a character whose rest is still to come.
fn unfinished(bytes: &[u8]) -> usize {
    let last = bytes
        .utf8_chunks()
        .last()
        .map_or(&[][..], |last| last.invalid());
    match str::from_utf8(last) {
        Err(error) if error.error_len().is_none() => last.len(),
        Ok(_) | Err(_) => 0,
    }
}

#[cfg(test)]
#[path = "outputs_tests.rs"]
mod tests;
