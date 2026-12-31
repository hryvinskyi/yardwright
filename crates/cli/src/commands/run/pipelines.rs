//! The pipelines of a checkout: the files in which the owner of the machine described them, which of
//! them a run can follow, to which the run settings lead, and which are named to whoever starts a run
//! elsewhere.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use yw_client::git_dirs::GitDirs;
use yw_client::paths::{own_dir, plain};
use yw_domain::run::pipeline::{MachinePipelines, PipelineChoice, PipelineName, PipelineTitle};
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

    /// The pipeline called `name`. The usual one has no file. Another of yw's own is followed only where
    /// no file has its name: what is wrong with a file of the owner's is said, and never passed over.
    fn pipeline(&self, name: &PipelineName) -> Result<Pipeline, Unfit> {
        let usual = Pipeline::feature();
        if name == usual.name() {
            return Ok(usual.clone());
        }
        self.described(name).or_else(|unfit| {
            let built_in = matches!(unfit, Unfit::Missing(_))
                .then(|| Pipeline::replaceable().find(|built_in| built_in.name() == name));
            built_in.flatten().cloned().ok_or(unfit)
        })
    }

    fn described(&self, name: &PipelineName) -> Result<Pipeline, Unfit> {
        let text = self.text(&file_of(name))?;
        read_pipeline(name.clone(), &text).map_err(Unfit::Description)
    }

    fn text(&self, file: &str) -> Result<String, Unfit> {
        let path = self.0.join(file);
        let unread = |error: io::Error| {
            if error.kind() == io::ErrorKind::NotFound {
                Unfit::Missing(file.to_owned())
            } else {
                tracing::debug!(%error, file, "a pipeline could not be read");
                Unfit::Unreadable
            }
        };
        let entry = fs::symlink_metadata(&path).map_err(unread)?;
        if entry.is_symlink() || is_link(&self.0) {
            return Err(Unfit::Linked);
        }
        if !entry.is_file() {
            return Err(Unfit::NoFile);
        }
        fs::read_to_string(&path).map_err(unread)
    }

    /// Everything that lies in the directory, by its name there.
    ///
    /// # Errors
    /// The file system's failure. A checkout without the directory has no pipeline of its own.
    fn files(&self) -> io::Result<Vec<String>> {
        let entries = match fs::read_dir(&self.0) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let mut files = entries
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect::<io::Result<Vec<String>>>()?;
        files.sort();
        Ok(files)
    }

    /// Everything that lies in the directory, by its name there, with the pipeline it describes.
    ///
    /// # Errors
    /// The file system's failure.
    fn all(&self) -> io::Result<Vec<(String, Result<Pipeline, Unfit>)>> {
        let found = self.files()?.into_iter().map(|file| {
            let name = name_in(&file).ok_or(Unfit::Name);
            let pipeline = name.and_then(|name| self.described(&name));
            (file, pipeline)
        });
        Ok(found.collect())
    }

    /// The names of the pipelines beside the usual one, whether a run can follow them or not: those
    /// described in the directory, and those of yw's own that a file there can replace.
    fn names(&self) -> BTreeSet<PipelineName> {
        let files = self.files().unwrap_or_else(|error| {
            tracing::debug!(%error, "the pipelines could not be listed");
            Vec::new()
        });
        let mut names: BTreeSet<_> = files.iter().filter_map(|file| name_in(file)).collect();
        names.remove(Pipeline::feature().name());
        names.extend(Pipeline::replaceable().map(|built_in| built_in.name().clone()));
        names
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

/// Whether the file at `path` is a link to another.
pub(super) fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|entry| entry.is_symlink())
}

/// One way in which the run settings lead a run to a pipeline.
struct Row {
    /// The label of the items it is for, in yw or on their issue; none for every item that no label leads
    /// elsewhere.
    label: Option<String>,
    name: PipelineName,
    found: Result<Pipeline, Unfit>,
}

/// Every way in which the run settings of a checkout lead a run to a pipeline, in the order they
/// count.
pub(super) struct Rows {
    labelled: Vec<Row>,
    otherwise: Row,
}

impl Rows {
    /// Those of `led`, which the run settings of the repository say.
    pub(super) fn of(dirs: &GitDirs, led: &Pipelines) -> Self {
        Self::by(&Descriptions::of(dirs), led)
    }

    fn by(descriptions: &Descriptions, led: &Pipelines) -> Self {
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
        }
    }

    fn all(&self) -> impl Iterator<Item = &Row> {
        self.labelled.iter().chain([&self.otherwise])
    }

    /// Whether one of them leads to a pipeline whose work is published. Of one that cannot be used
    /// nobody knows it, so it may.
    pub(super) fn may_publish(&self) -> bool {
        let answers = |row: &Row| row.found.as_ref().is_ok_and(|found| !found.has_work());
        !self.all().all(answers)
    }

    /// A sentence on each way that leads to a pipeline no run can follow.
    pub(super) fn amiss(&self) -> Vec<String> {
        let told = |row: &Row| {
            let unfit = row.found.as_ref().err()?;
            let items = row.label.as_ref().map_or_else(
                || "items without such a label".to_owned(),
                |label| format!("items labelled '{label}'"),
            );
            Some(sentence(&format!(
                "{items} get no run here unless another pipeline is chosen, as the pipeline {} cannot be used: {unfit}",
                row.name
            )))
        };
        self.all().filter_map(told).collect()
    }
}

/// The pipelines a machine names to its member, who chooses among them when a run is started
/// elsewhere, as their descriptions read now.
pub(super) struct Offer {
    /// Those of yw's own and those described here, [`MachinePipelines::MAX`] at most. Why one is unfit is
    /// not kept: the reason may repeat its description, and what is named here leaves the machine.
    pub(super) named: BTreeMap<PipelineName, PipelineChoice>,
    /// Those there was no place for, in the order they would have been named.
    pub(super) left_out: Vec<PipelineName>,
    /// Whether a run can follow one of those named without a review. One with a review it always can:
    /// the usual one has it.
    pub(super) has_unreviewed: bool,
    /// Whether a run can follow one of those named that makes no change, so that nothing is judged.
    pub(super) has_answering: bool,
}

impl Offer {
    /// The offer of the repository, whose run settings lead to `led`: those are named right after yw's
    /// own.
    pub(super) fn of(dirs: &GitDirs, led: &Pipelines) -> Self {
        Self::by(&Descriptions::of(dirs), led)
    }

    fn by(descriptions: &Descriptions, led: &Pipelines) -> Self {
        let mut others = descriptions.names();
        let labelled = led.labelled().iter().map(|row| row.pipeline.clone());
        let led = labelled.chain([led.by_labels(&[])]);
        let built_in = Pipeline::replaceable().map(|built_in| built_in.name().clone());
        let mut order = vec![Pipeline::feature().name().clone()];
        order.extend(built_in.chain(led).filter(|name| others.remove(name)));
        order.extend(others);
        let left_out = order.split_off(order.len().min(MachinePipelines::MAX));
        let (mut has_unreviewed, mut has_answering) = (false, false);
        let named = order.into_iter().map(|name| {
            let fit = descriptions.pipeline(&name);
            let choice = fit.map_or(PipelineChoice::Unfit, |pipeline| {
                has_unreviewed |= !pipeline.has_review();
                has_answering |= !pipeline.has_work();
                PipelineChoice::Fit(PipelineTitle::shown(&name, pipeline.title()))
            });
            (name, choice)
        });
        Self {
            named: named.collect(),
            left_out,
            has_unreviewed,
            has_answering,
        }
    }
}

#[cfg(test)]
#[path = "pipelines_tests.rs"]
mod tests;
