//! The pipelines of a checkout: the files in which the owner of the machine described them, which of
//! them a run can follow, and to which the run settings lead.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use yw_client::git_dirs::GitDirs;
use yw_client::paths::{own_dir, plain};
use yw_domain::run::pipeline::PipelineName;
use yw_run::Pipeline;
use yw_run_local::{PipelineFileError, Pipelines, read_pipeline};

use crate::failure::{Failure, sentence};

#[path = "listing.rs"]
mod listing;
pub(super) use listing::list;

/// The directory of the descriptions, in yw's own directory of the repository's git directory.
const DIRECTORY: &str = "pipelines";

/// What the name of a description ends with, after the name of its pipeline.
const SUFFIX: &str = ".toml";

/// Why a run cannot follow what is found under a name.
#[derive(Debug)]
pub(super) enum Unfit {
    /// There is no such file.
    Missing(String),
    /// The name of the file is no pipeline's.
    Name,
    /// A link leads to it. What lies elsewhere may be in reach of a branch, and a description names
    /// commands that run as the person.
    Linked,
    /// It is a directory or something else that is no file.
    NoFile,
    /// The system does not give its text.
    Unreadable,
    /// Its text describes no pipeline.
    Description(PipelineFileError),
}

impl fmt::Display for Unfit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(file) => write!(f, "there is no {file}"),
            Self::Name => write!(
                f,
                "the file of a pipeline has the pipeline's name and {SUFFIX}, and that name is 1 to {} lowercase letters, digits and '-', and begins with a letter or a digit",
                PipelineName::MAX_CHARS
            ),
            Self::Linked => {
                f.write_str("it is reached by a link, and the file itself has to lie there")
            }
            Self::NoFile => f.write_str("it is not a file"),
            Self::Unreadable => f.write_str("its text cannot be read"),
            Self::Description(error) => error.fmt(f),
        }
    }
}

/// The files that describe the pipelines of a checkout, by the directory they lie in.
#[derive(Debug)]
pub(super) struct Descriptions(PathBuf);

impl Descriptions {
    /// Those of the repository, which every worktree of it has in common.
    pub(super) fn of(dirs: &GitDirs) -> Self {
        Self(own_dir(&plain(dirs.common_dir())).join(DIRECTORY))
    }

    /// The pipeline called `name`, for a run that is to follow it.
    ///
    /// # Errors
    /// The [`Failure`] such a run ends with when there is none, or none that a run can follow.
    pub(super) fn named(&self, name: &PipelineName) -> Result<Pipeline, Failure> {
        self.pipeline(name)
            .map_err(|unfit| self.refusal(name, &unfit))
    }

    /// The pipeline called `name`. The usual one has no file.
    fn pipeline(&self, name: &PipelineName) -> Result<Pipeline, Unfit> {
        let usual = Pipeline::feature();
        if name == usual.name() {
            Ok(usual.clone())
        } else {
            self.described(name)
        }
    }

    fn described(&self, name: &PipelineName) -> Result<Pipeline, Unfit> {
        let text = self.text(&file_of(name))?;
        read_pipeline(name.clone(), &text).map_err(Unfit::Description)
    }

    fn text(&self, file: &str) -> Result<String, Unfit> {
        let path = self.0.join(file);
        if is_link(&self.0) {
            return Err(Unfit::Linked);
        }
        let unread = |error: io::Error| {
            if error.kind() == io::ErrorKind::NotFound {
                Unfit::Missing(file.to_owned())
            } else {
                tracing::debug!(%error, file, "a pipeline could not be read");
                Unfit::Unreadable
            }
        };
        let entry = fs::symlink_metadata(&path).map_err(unread)?;
        if entry.is_symlink() {
            return Err(Unfit::Linked);
        }
        if !entry.is_file() {
            return Err(Unfit::NoFile);
        }
        fs::read_to_string(&path).map_err(unread)
    }

    /// Everything that lies in the directory, by its name there, with the pipeline it describes.
    ///
    /// # Errors
    /// The file system's failure. A checkout without the directory has no pipeline of its own.
    fn all(&self) -> io::Result<Vec<(String, Result<Pipeline, Unfit>)>> {
        let entries = match fs::read_dir(&self.0) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let mut files = entries
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect::<io::Result<Vec<String>>>()?;
        files.sort();
        let found = files.into_iter().map(|file| {
            let name = name_in(&file).ok_or(Unfit::Name);
            let pipeline = name.and_then(|name| self.described(&name));
            (file, pipeline)
        });
        Ok(found.collect())
    }

    /// The end of a run that was to follow the pipeline `name`.
    fn refusal(&self, name: &PipelineName, unfit: &Unfit) -> Failure {
        let path = self.0.join(file_of(name));
        let path = path.display();
        if matches!(unfit, Unfit::Missing(_)) {
            return Failure::config(
                "unknown_run_pipeline",
                format!(
                    "This checkout has no pipeline {name}: {path} does not exist. yw run pipelines lists those it has."
                ),
            );
        }
        let why = sentence(&format!(
            "the pipeline {name} cannot be used: {path}: {unfit}"
        ));
        // The reason can repeat what the file holds.
        Failure::config("invalid_run_pipeline", why).telling(format!(
            "The pipeline {name} of this checkout cannot be used."
        ))
    }
}

fn file_of(name: &PipelineName) -> String {
    format!("{name}{SUFFIX}")
}

/// The name of the pipeline that `file` describes by its own name.
fn name_in(file: &str) -> Option<PipelineName> {
    PipelineName::parse(file.strip_suffix(SUFFIX)?).ok()
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|entry| entry.is_symlink())
}

/// One way in which the run settings lead a run to a pipeline.
struct Row {
    /// The label of the issues it is for; none for every item that no label leads elsewhere.
    label: Option<String>,
    name: PipelineName,
    found: Result<Pipeline, Unfit>,
}

/// Every way in which the run settings of a checkout lead a run to a pipeline, in the order they
/// count.
pub(super) struct Rows {
    labelled: Vec<Row>,
    otherwise: Row,
    descriptions: Descriptions,
}

impl Rows {
    /// Those of `led`, which the run settings of the repository say.
    pub(super) fn of(dirs: &GitDirs, led: &Pipelines) -> Self {
        Self::by(Descriptions::of(dirs), led)
    }

    fn by(descriptions: Descriptions, led: &Pipelines) -> Self {
        let row = |label: Option<String>, name: PipelineName| Row {
            label,
            found: descriptions.pipeline(&name),
            name,
        };
        let labelled = led.labelled().iter();
        Self {
            labelled: labelled
                .map(|led| row(Some(led.label.to_string()), led.pipeline.clone()))
                .collect(),
            otherwise: row(None, led.by_labels(&[])),
            descriptions,
        }
    }

    fn all(&self) -> impl Iterator<Item = &Row> {
        self.labelled.iter().chain([&self.otherwise])
    }

    /// Whether the runs that can follow their pipeline have their work reviewed, each answer once
    /// and those with a review first; nothing when no run can.
    pub(super) fn reviews(&self) -> impl Iterator<Item = bool> {
        [true, false].into_iter().filter(|reviewed| {
            let mut fit = self.all().filter_map(|row| row.found.as_ref().ok());
            fit.any(|pipeline| pipeline.has_review() == *reviewed)
        })
    }

    /// Why no run can follow its pipeline, told by that of an item without a label; none when some
    /// run can.
    pub(super) fn refusal(&self) -> Option<Failure> {
        if self.all().any(|row| row.found.is_ok()) {
            return None;
        }
        let Row { name, found, .. } = &self.otherwise;
        let unfit = found.as_ref().err()?;
        Some(self.descriptions.refusal(name, unfit))
    }

    /// A sentence on each way that leads to a pipeline no run can follow.
    pub(super) fn amiss(&self) -> Vec<String> {
        let told = |row: &Row| {
            let unfit = row.found.as_ref().err()?;
            let items = row.label.as_ref().map_or_else(
                || "items without such a label".to_owned(),
                |label| format!("issues labelled '{label}'"),
            );
            Some(sentence(&format!(
                "{items} get no run here, as the pipeline {} cannot be used: {unfit}",
                row.name
            )))
        };
        self.all().filter_map(told).collect()
    }
}

#[cfg(test)]
#[path = "pipelines_tests.rs"]
mod tests;
