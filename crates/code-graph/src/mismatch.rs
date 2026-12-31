//! Why what a build or its tests handed over is not taken in.

use std::fmt;

use yw_code_model::names::RelativePath;

/// The longest part of a refused file that is repeated, in characters.
const MOST_REPEATED: usize = 200;

/// The first thing by which a file of a build is not what its manifest says, or not of this code.
///
/// The names in it were written by whoever wrote the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mismatch {
    /// The manifest has another form, or a field that nobody knows.
    Manifest {
        /// The line where reading it ended.
        line: usize,
        /// The column there.
        column: usize,
    },
    /// A name in the manifest is empty, too long or not printable.
    Name(&'static str),
    /// There is more of something than is read.
    TooMuch(&'static str),
    /// The checkout has no commit of this full name.
    Revision(String),
    /// The build was made of another repository.
    Repository {
        /// The one that the manifest names.
        said: String,
        /// Those that the checkout knows itself by.
        here: String,
    },
    /// A manifest or a lock file of the build is another one at the commit, or is not read there.
    Input(String),
    /// Another program made the file.
    Program {
        /// The one that the manifest names, with its version.
        said: String,
        /// The one that the file names.
        found: String,
    },
    /// The files were read below another root.
    Root {
        /// The one that the manifest names.
        said: String,
        /// The one that the file names.
        found: String,
    },
    /// The index says nothing of what made it, or says it twice.
    Undescribed,
    /// The file has another digest than the manifest names.
    Digest,
    /// A path leads out of the repository, or is none.
    Path(String),
    /// The manifest names no file at all.
    NoFiles,
    /// The index is of a file that the manifest does not name.
    NotNamed(RelativePath),
    /// The manifest names a file that the index is not of.
    NotCovered(String),
    /// The graph has no such file at the commit.
    NoFile(RelativePath),
    /// The build read another text of a file than the commit has.
    OtherText(RelativePath),
    /// The index speaks of one file twice.
    Twice(RelativePath),
    /// It is not known what the columns are counted in, and at this place it matters.
    Units {
        /// The file.
        path: RelativePath,
        /// The line, counted from one.
        line: i64,
    },
    /// A file has no such place.
    Place {
        /// The file.
        path: RelativePath,
        /// The line, counted from one.
        line: i64,
    },
    /// The index is not written as one.
    Broken,
    /// A line of a report has another form than it has to.
    Line(u64),
    /// A report ends inside a part.
    Cut,
}

impl Mismatch {
    /// That the manifest has another form.
    pub(crate) fn manifest(error: &serde_json::Error) -> Self {
        Self::Manifest {
            line: error.line(),
            column: error.column(),
        }
    }
}

impl fmt::Display for Mismatch {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Manifest { line, column } => write!(
                to,
                "the manifest cannot be read at line {line}, column {column}"
            ),
            Self::Name(what) => write!(
                to,
                "the manifest needs a printable text of a common length for {what}"
            ),
            Self::TooMuch(what) => write!(to, "there is more than is read of {what}"),
            Self::Revision(name) => write!(
                to,
                "the manifest needs the full name of a commit of this checkout, and {} is none",
                beginning(name)
            ),
            Self::Repository { said, here } => write!(
                to,
                "the build was made of {}, and this is a checkout of {}",
                beginning(said),
                beginning(here)
            ),
            Self::Input(path) => write!(
                to,
                "the build read another {} than the graph reads at that commit",
                beginning(path)
            ),
            Self::Program { said, found } => write!(
                to,
                "the manifest names the program {}, and the index was made by {}",
                beginning(said),
                beginning(found)
            ),
            Self::Root { said, found } => write!(
                to,
                "the manifest names the root {}, and the index was made below {}",
                beginning(said),
                beginning(found)
            ),
            Self::Undescribed => {
                to.write_str("the index does not say once which program made it below which root")
            }
            Self::Digest => to.write_str("it has another digest than the manifest names"),
            Self::Path(path) => write!(to, "{} is no path inside the repository", beginning(path)),
            Self::NoFiles => to.write_str("the manifest names no file that the index is of"),
            Self::NotNamed(path) => write!(
                to,
                "the index is of {path}, and the manifest does not name that file"
            ),
            Self::NotCovered(path) => write!(
                to,
                "the manifest names {}, and the index says nothing of that file",
                beginning(path)
            ),
            Self::NoFile(path) => write!(to, "the graph has no file {path} at that commit"),
            Self::OtherText(path) => {
                write!(to, "the build read another {path} than the commit has")
            }
            Self::Twice(path) => write!(to, "the index speaks of {path} twice"),
            Self::Units { path, line } => write!(
                to,
                "it is not known what the index counts columns in, which matters in {path} at line {line}"
            ),
            Self::Place { path, line } => {
                write!(to, "{path} has no such place as is named at line {line}")
            }
            Self::Broken => to.write_str("the index is not written as one"),
            Self::Line(line) => write!(to, "line {line} of the report cannot be read"),
            Self::Cut => to.write_str("the report ends inside a part"),
        }
    }
}

/// The beginning of a text that somebody else wrote.
fn beginning(text: &str) -> String {
    let mut told: String = text.chars().take(MOST_REPEATED).collect();
    if told.len() < text.len() {
        told.push('…');
    }
    told
}
