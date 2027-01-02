//! The pipelines of a checkout: the files in which the owner of the machine described them, which of
//! them a run can follow, and to which the run settings lead.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use time::OffsetDateTime;

use yw_client::git_dirs::GitDirs;
use yw_client::paths::{own_dir, plain};
use yw_domain::run::pipeline::PipelineName;
use yw_run::Pipeline;
use yw_run_local::{PipelineFileError, Pipelines, RunSettings, knows_executors_of, read_pipeline};

use crate::failure::{Failure, sentence};

#[path = "listing.rs"]
mod listing;
pub(super) use listing::list;
#[path = "looking.rs"]
mod looking;
pub(super) use looking::{foresee, show};
#[path = "offer.rs"]
mod offer;
pub(super) use offer::Offer;
#[path = "versions.rs"]
mod versions;
pub(super) use versions::Version;
use versions::Versions;
pub(super) use versions::{difference, versions};

/// The directory of the descriptions, in yw's own directory of the repository's git directory.
const DIRECTORY: &str = "pipelines";

/// The directory beside it of the versions of each description.
const VERSIONS: &str = "pipeline-versions";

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
pub(in crate::commands) struct Descriptions(PathBuf);

impl Descriptions {
    /// Those of the repository, which every worktree of it has in common.
    pub(in crate::commands) fn of(dirs: &GitDirs) -> Self {
        Self(own_dir(&plain(dirs.common_dir())).join(DIRECTORY))
    }

    /// The pipeline called `name`, for a run that is to follow it.
    ///
    /// # Errors
    /// The [`Failure`] such a run ends with when there is none, or none that a run can follow.
    pub(in crate::commands) fn named(&self, name: &PipelineName) -> Result<Pipeline, Failure> {
        self.pipeline(name)
            .map_err(|unfit| self.refusal(name, &unfit))
    }

    /// The same for a run that begins now: the text it began with is one of the versions of its description
    /// from then on.
    ///
    /// # Errors
    /// Those of [`Descriptions::named`]. That the version could not be kept stops no run.
    pub(in crate::commands) fn begun_with(&self, name: &PipelineName) -> Result<Pipeline, Failure> {
        let (pipeline, text) = self
            .found(name)
            .map_err(|unfit| self.refusal(name, &unfit))?;
        if let Some(text) = text
            && let Err(error) = self.versions(name).keep(&text, OffsetDateTime::now_utc())
        {
            tracing::debug!(%error, %name, "the version of a pipeline could not be kept");
        }
        Ok(pipeline)
    }

    /// The versions of the description of `name`.
    pub(super) fn versions(&self, name: &PipelineName) -> Versions {
        Versions::in_dir(self.0.with_file_name(VERSIONS).join(name.as_str()))
    }

    /// The pipeline called `name`. The usual one has no file. Another of yw's own is followed only where
    /// no file has its name: what is wrong with a file of the owner's is said, and never passed over.
    fn pipeline(&self, name: &PipelineName) -> Result<Pipeline, Unfit> {
        self.found(name).map(|(pipeline, _)| pipeline)
    }

    /// The pipeline called `name`, with the text that describes it where a file does.
    pub(super) fn found(&self, name: &PipelineName) -> Result<(Pipeline, Option<String>), Unfit> {
        let usual = Pipeline::feature();
        if name == usual.name() {
            return Ok((usual.clone(), None));
        }
        let text = match self.text_of(name) {
            Ok(text) => text,
            Err(unfit) => {
                let built_in = matches!(unfit, Unfit::Missing(_))
                    .then(|| Pipeline::replaceable().find(|built_in| built_in.name() == name));
                let built_in = built_in.flatten().cloned().ok_or(unfit)?;
                return Ok((built_in, None));
            }
        };
        let pipeline = read_pipeline(name.clone(), &text).map_err(Unfit::Description)?;
        Ok((pipeline, Some(text)))
    }

    /// The path of the file that describes the pipeline `name`, whether it is there or not.
    pub(super) fn path_of(&self, name: &PipelineName) -> PathBuf {
        self.0.join(file_of(name))
    }

    /// The text of the file that describes the pipeline `name`.
    ///
    /// # Errors
    /// Why there is none.
    pub(super) fn text_of(&self, name: &PipelineName) -> Result<String, Unfit> {
        self.text(&file_of(name))
    }

    /// The directory they lie in.
    pub(super) fn directory(&self) -> &Path {
        &self.0
    }

    /// The file that describes the pipeline `name` here; none where yw's own is followed.
    fn file_behind(&self, name: &PipelineName) -> Option<PathBuf> {
        let file = self.path_of(name);
        (name != Pipeline::feature().name() && file.exists()).then_some(file)
    }

    fn described(&self, name: &PipelineName) -> Result<Pipeline, Unfit> {
        let text = self.text_of(name)?;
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
        self.names_read().unwrap_or_else(|error| {
            tracing::debug!(%error, "the pipelines could not be listed");
            with_built_in(BTreeSet::new())
        })
    }

    /// The same.
    ///
    /// # Errors
    /// The file system's failure.
    pub(super) fn names_read(&self) -> io::Result<BTreeSet<PipelineName>> {
        let files = self.files()?;
        let mut names: BTreeSet<_> = files.iter().filter_map(|file| name_in(file)).collect();
        names.remove(Pipeline::feature().name());
        Ok(with_built_in(names))
    }

    /// The end of a run that was to follow the pipeline `name`.
    fn refusal(&self, name: &PipelineName, unfit: &Unfit) -> Failure {
        let path = self.path_of(name);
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

/// Whether the `settings` know every place that a command of the `pipeline` runs in.
///
/// # Errors
/// The [`Failure`] a run that was to follow it ends with.
pub(in crate::commands) fn fits_settings(
    pipeline: &Pipeline,
    settings: &RunSettings,
) -> Result<(), Failure> {
    knows_executors_of(settings, pipeline).map_err(|unknown| {
        let name = pipeline.name();
        let why = format!("the pipeline {name} cannot be used here: {unknown}");
        Failure::config("invalid_run_pipeline", sentence(&why))
    })
}

/// `names` with those of yw's own that a file can replace.
fn with_built_in(mut names: BTreeSet<PipelineName>) -> BTreeSet<PipelineName> {
    names.extend(Pipeline::replaceable().map(|built_in| built_in.name().clone()));
    names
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

#[cfg(test)]
#[path = "pipelines_tests.rs"]
mod tests;
