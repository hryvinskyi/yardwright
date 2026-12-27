//! What a run changed so far against the commit its work goes from: every file, with its lines as
//! git shows them. Its machine tells the latest of it after each commit, in a size the server takes
//! at once: what does not fit is counted and named, without its lines.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::commit::CommitSha;
use crate::text::string_value;

/// The path of a changed file within its repository, as git names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ChangedPath(String);

/// Why a text is no path of a changed file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the path of a changed file is 1 to 4096 bytes, and has no zero byte")]
pub struct ChangedPathError;

impl ChangedPath {
    /// The longest path, in bytes.
    pub const MAX_BYTES: usize = 4096;

    /// Parses a path.
    ///
    /// # Errors
    /// [`ChangedPathError`] for an empty one, one too long and one with a zero byte.
    pub fn parse(text: &str) -> Result<Self, ChangedPathError> {
        if (1..=Self::MAX_BYTES).contains(&text.len()) && !text.contains('\0') {
            Ok(Self(text.to_owned()))
        } else {
            Err(ChangedPathError)
        }
    }
}

string_value!(ChangedPath, ChangedPathError);

/// What became of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    /// It is new.
    Added,
    /// It was there before, under this path or another.
    Changed,
    /// It is gone.
    Deleted,
}

/// The lines of a changed file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilePatch {
    /// The changed lines with those around them, from git's first `@@` on; empty when only its path
    /// or its rights changed.
    Text(String),
    /// Git shows no lines of the file: it holds no text, or the repository's attributes say `-diff`.
    Binary,
    /// The lines are too many to be told, or the machine's connection was too slow for them.
    LeftOut,
}

/// A file a run changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedFile {
    /// Where it is, or where it was when it is gone.
    pub path: ChangedPath,
    /// Where it was before, when it was moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<ChangedPath>,
    /// What became of it.
    pub kind: ChangeKind,
    /// How many lines are new in it.
    pub added: u32,
    /// How many are gone from it.
    pub removed: u32,
    /// The lines.
    pub patch: FilePatch,
}

impl ChangedFile {
    /// What a file takes besides its path and its lines.
    const FRAME: usize = 160;

    /// How much its names take of what is told at once.
    fn names(&self) -> usize {
        let from = self.from.as_ref().map_or(0, |from| told(from.as_str()));
        Self::FRAME + told(self.path.as_str()) + from
    }

    /// How much its lines take.
    fn lines(&self) -> usize {
        match &self.patch {
            FilePatch::Text(text) => told(text),
            FilePatch::Binary | FilePatch::LeftOut => 0,
        }
    }
}

/// How long `text` is in JSON, in bytes.
fn told(text: &str) -> usize {
    text.bytes()
        .map(|byte| match byte {
            b'"' | b'\\' | b'\n' | b'\r' | b'\t' => 2,
            0..=0x1f => 6,
            _ => 1,
        })
        .sum()
}

/// How much a run changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangesTally {
    /// How many files.
    pub files: u32,
    /// How many lines are new.
    pub added: u32,
    /// How many are gone.
    pub removed: u32,
}

/// How much a run changed so far, without its files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct ChangedSoFar {
    /// How many times its changes were told. The same commits can be told with more of their lines,
    /// so this and no commit says whether there is something new to read.
    pub told: u64,
    /// How much was changed.
    #[serde(flatten)]
    pub tally: ChangesTally,
}

/// What a run changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Fields", into = "Fields")]
pub struct RunChanges {
    base: CommitSha,
    head: CommitSha,
    files: Vec<ChangedFile>,
    tally: ChangesTally,
}

/// Why changes are not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RunChangesError {
    /// More is told than fits.
    #[error("the changes of a run are 1.75 MiB of JSON at most, and 256 KiB in one file")]
    TooLarge,
    /// Fewer files are counted than are named.
    #[error("the changes of a run count every file that is named")]
    Miscounted,
}

impl RunChanges {
    /// The most the files take together, in bytes of JSON.
    pub const MAX_BYTES: usize = 1792 * 1024;

    /// The most the lines of one file take.
    pub const MAX_FILE_BYTES: usize = 256 * 1024;

    /// The most the names of the files take, so that some lines are told of any change.
    const MAX_NAMES: usize = Self::MAX_BYTES / 2;

    /// The most the lines of all files take together.
    pub const MAX_LINES: usize = Self::MAX_BYTES - Self::MAX_NAMES;

    /// What `files` came to between `base` and `head`, as much of it as fits: all are counted, those
    /// first in the order are named, and of these the ones there is room for have their lines.
    pub fn of(base: CommitSha, head: CommitSha, files: Vec<ChangedFile>) -> Self {
        let tally = tally(&files);
        let mut names = 0;
        let named = files.into_iter().take_while(|file| {
            names += file.names();
            names <= Self::MAX_NAMES
        });
        let whole = Self {
            base,
            head,
            files: named.collect(),
            tally,
        };
        whole.within(Self::MAX_LINES)
    }

    /// The same with the lines of only the files there is room for in `room` bytes of JSON, those
    /// first in the order first.
    #[must_use]
    pub fn within(mut self, mut room: usize) -> Self {
        for file in &mut self.files {
            let lines = file.lines();
            if lines > Self::MAX_FILE_BYTES || lines > room {
                file.patch = FilePatch::LeftOut;
            } else {
                room -= lines;
            }
        }
        self
    }

    /// The commit the work goes from.
    pub const fn base(&self) -> &CommitSha {
        &self.base
    }

    /// The last commit of the work.
    pub const fn head(&self) -> &CommitSha {
        &self.head
    }

    /// The files that are named.
    pub fn files(&self) -> &[ChangedFile] {
        &self.files
    }

    /// How much was changed, the files that are not named included.
    pub const fn tally(&self) -> ChangesTally {
        self.tally
    }
}

fn tally(files: &[ChangedFile]) -> ChangesTally {
    ChangesTally {
        files: u32::try_from(files.len()).unwrap_or(u32::MAX),
        added: in_all(files, |file| file.added),
        removed: in_all(files, |file| file.removed),
    }
}

/// What `lines` says of the files together.
fn in_all(files: &[ChangedFile], lines: impl Fn(&ChangedFile) -> u32) -> u32 {
    files
        .iter()
        .fold(0, |sum, file| sum.saturating_add(lines(file)))
}

/// The changes as they are told.
#[derive(Clone, Serialize, Deserialize)]
struct Fields {
    base: CommitSha,
    head: CommitSha,
    files: Vec<ChangedFile>,
    tally: ChangesTally,
}

impl TryFrom<Fields> for RunChanges {
    type Error = RunChangesError;

    fn try_from(fields: Fields) -> Result<Self, Self::Error> {
        let Fields {
            base,
            head,
            files,
            tally: counted,
        } = fields;
        let whole: usize = files.iter().map(|file| file.names() + file.lines()).sum();
        if whole > Self::MAX_BYTES || files.iter().any(|file| file.lines() > Self::MAX_FILE_BYTES) {
            return Err(RunChangesError::TooLarge);
        }
        let named = tally(&files);
        if counted.files < named.files
            || counted.added < named.added
            || counted.removed < named.removed
        {
            return Err(RunChangesError::Miscounted);
        }
        Ok(Self {
            base,
            head,
            files,
            tally: counted,
        })
    }
}

impl From<RunChanges> for Fields {
    fn from(changes: RunChanges) -> Self {
        Self {
            base: changes.base,
            head: changes.head,
            files: changes.files,
            tally: changes.tally,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha(text: &str) -> CommitSha {
        CommitSha::parse(text).unwrap()
    }

    fn file(path: &str, lines: String) -> ChangedFile {
        ChangedFile {
            path: ChangedPath::parse(path).unwrap(),
            from: None,
            kind: ChangeKind::Changed,
            added: 2,
            removed: 1,
            patch: FilePatch::Text(lines),
        }
    }

    fn of(files: Vec<ChangedFile>) -> RunChanges {
        RunChanges::of(sha("aaaa"), sha("bbbb"), files)
    }

    /// Whether each named file has its lines.
    fn whole(changes: &RunChanges) -> Vec<bool> {
        let has = |file: &ChangedFile| matches!(file.patch, FilePatch::Text(_));
        changes.files().iter().map(has).collect()
    }

    #[test]
    fn a_file_too_long_to_be_told_is_named_without_its_lines_and_the_others_keep_theirs() {
        let most = RunChanges::MAX_FILE_BYTES;
        let changes = of(vec![
            file("a", "x".repeat(most + 1)),
            file("b", "x".repeat(most)),
            file("c", "\n".repeat(most / 2 + 1)),
        ]);
        assert_eq!(whole(&changes), [false, true, false]);
        assert_eq!(changes.tally().added, 6);
    }

    #[test]
    fn a_change_too_large_to_be_told_is_counted_whole_and_what_is_told_of_it_is_taken() {
        let long = "p".repeat(ChangedPath::MAX_BYTES - 5);
        let files = (0..1000).map(|n| file(&format!("{long}{n:05}"), "\"".repeat(50_000)));
        let changes = of(files.collect());
        let named = changes.files().len();
        assert!((1..1000).contains(&named), "{named}");
        assert!(whole(&changes)[0] && !whole(&changes)[named - 1]);
        assert_eq!(changes.tally().files, 1000);

        let told = serde_json::to_string(&changes).unwrap();
        assert!(told.len() <= RunChanges::MAX_BYTES + 512, "{}", told.len());
        assert_eq!(serde_json::from_str::<RunChanges>(&told).unwrap(), changes);
    }

    #[test]
    fn changes_that_are_too_large_or_count_fewer_files_than_they_name_are_not_taken() {
        let changes = of(vec![file("a", String::new())]);
        let refused = |edit: fn(&mut serde_json::Value)| {
            let mut told = serde_json::to_value(&changes).unwrap();
            edit(&mut told);
            serde_json::from_value::<RunChanges>(told)
                .unwrap_err()
                .to_string()
        };
        let long = refused(|told| {
            told["files"][0]["patch"]["text"] = "x".repeat(RunChanges::MAX_FILE_BYTES + 1).into();
        });
        assert_eq!(long, RunChangesError::TooLarge.to_string());
        let miscounted = RunChangesError::Miscounted.to_string();
        assert_eq!(
            refused(|told| told["tally"]["files"] = 0.into()),
            miscounted
        );
        assert_eq!(
            refused(|told| told["tally"]["removed"] = 0.into()),
            miscounted
        );
    }
}
