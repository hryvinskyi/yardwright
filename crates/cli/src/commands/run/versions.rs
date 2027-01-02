//! The versions of the file that describes a pipeline: each text that a run began with or that was saved from the browser, what `yw run pipelines
//! versions` prints of them, and how two of them differ for `yw run pipelines diff`.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_client::state::write_json_durably;
use yw_domain::run::pipeline::PipelineName;
use yw_run::Pipeline;
use yw_text_history::{Fate, compared};

use super::super::super::kept::Alone;
use super::super::work::checkout_here;
use super::{Descriptions, Unfit, file_of};
use crate::context::Context;
use crate::failure::{Failure, sentence};
use crate::output::moment;

/// The file that holds them, in their directory.
const KEPT: &str = "versions.json";

/// How many are kept of one description. The oldest goes first.
const MOST: usize = 100;

/// How many lines that did not change are shown before and after one that did.
const AROUND: usize = 3;

/// One text of a description.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::commands::run) struct Version {
    /// From 1, and never given again.
    pub(in crate::commands::run) number: u32,
    /// When a run began with it first since the version before it, or when it was saved from the browser.
    #[serde(with = "time::serde::rfc3339")]
    pub(in crate::commands::run) since: OffsetDateTime,
    pub(in crate::commands::run) text: String,
}

/// The versions of one description, by the directory they are kept in.
#[derive(Debug)]
pub(in crate::commands::run) struct Versions(PathBuf);

impl Versions {
    pub(super) const fn in_dir(dir: PathBuf) -> Self {
        Self(dir)
    }

    /// All of them, the oldest first.
    ///
    /// # Errors
    /// They are there and cannot be read.
    pub(in crate::commands::run) fn all(&self) -> io::Result<Vec<Version>> {
        match fs::read(self.0.join(KEPT)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            kept => Ok(serde_json::from_slice(&kept?)?),
        }
    }

    /// Has `text` be the last of them, `now` if it was not.
    ///
    /// # Errors
    /// What the system says, and what keeps the earlier ones from being read: they are not written over.
    pub(in crate::commands::run) fn keep(&self, text: &str, now: OffsetDateTime) -> io::Result<()> {
        let is_last = |kept: &[Version]| kept.last().is_some_and(|last| last.text == text);
        if is_last(&self.all()?) {
            return Ok(());
        }
        let alone = Alone::in_dir(&self.0)?.ok_or(io::ErrorKind::WouldBlock)?;
        let mut kept = self.all()?;
        if !is_last(&kept) {
            kept.push(Version {
                number: kept.last().map_or(1, |last| last.number.saturating_add(1)),
                since: now,
                text: text.to_owned(),
            });
            kept.drain(..kept.len().saturating_sub(MOST));
            write_json_durably(&self.0.join(KEPT), &kept)?;
        }
        drop(alone);
        Ok(())
    }
}

/// The description of a pipeline as it is and as it was.
struct Described {
    name: PipelineName,
    versions: Vec<Version>,
    /// The text of the file, or why it has none that can be read.
    now: Result<String, Unfit>,
}

impl Described {
    fn here(name: &PipelineName, ctx: &Context) -> Result<Self, Failure> {
        let (dirs, _) = checkout_here(ctx)?;
        Self::of(name, &Descriptions::of(&dirs))
    }

    fn of(name: &PipelineName, descriptions: &Descriptions) -> Result<Self, Failure> {
        let kept = descriptions.versions(name);
        let versions = kept.all().map_err(|error| {
            let file = kept.0.join(KEPT);
            let why = sentence(&format!("{} cannot be read: {error}", file.display()));
            Failure::config("unreadable_pipeline_versions", why).telling(format!(
                "The versions of the pipeline {name} cannot be read."
            ))
        })?;
        let now = descriptions.text(&file_of(name));
        if versions.is_empty()
            && let Err(unfit) = &now
        {
            let is_built_in = matches!(unfit, Unfit::Missing(_))
                && (name == Pipeline::feature().name()
                    || Pipeline::replaceable().any(|built_in| built_in.name() == name));
            return Err(if is_built_in {
                Failure::config(
                    "no_pipeline_versions",
                    format!(
                        "The pipeline {name} comes with yw and has no file here, so it has no versions."
                    ),
                )
            } else {
                descriptions.refusal(name, unfit)
            });
        }
        Ok(Self {
            name: name.clone(),
            versions,
            now,
        })
    }

    fn version(&self, number: u32) -> Result<&Version, Failure> {
        let mut versions = self.versions.iter();
        versions
            .find(|version| version.number == number)
            .ok_or_else(|| {
                let name = &self.name;
                let why = format!(
                    "The pipeline {name} has no version {number} here. yw run pipelines versions {name} lists those it has."
                );
                Failure::config("unknown_pipeline_version", why)
            })
    }

    fn now(&self) -> Result<&str, Failure> {
        self.now.as_deref().map_err(|unfit| {
            let why = sentence(&format!(
                "the file of the pipeline {} cannot be compared: {unfit}",
                self.name
            ));
            Failure::config("unreadable_pipeline", why)
        })
    }

    /// What `from` and `to` name, or what stands in their place.
    fn pair(&self, from: Option<u32>, to: Option<u32>) -> Result<(&Version, &str), Failure> {
        let later = match to {
            Some(to) => &self.version(to)?.text,
            None => self.now()?,
        };
        let earlier = match from {
            Some(from) => self.version(from)?,
            None => {
                let mut versions = self.versions.iter().rev();
                versions
                    .find(|version| version.text != later)
                    .or_else(|| self.versions.last())
                    .ok_or_else(|| {
                        let why = format!(
                            "No run began with the pipeline {} here yet and nobody saved it from the browser, so it has no version to compare with.",
                            self.name
                        );
                        Failure::config("no_pipeline_versions", why)
                    })?
            }
        };
        Ok((earlier, later))
    }
}

/// `yw run pipelines versions` as fields.
#[derive(Serialize)]
struct Listed<'d> {
    name: &'d PipelineName,
    versions: Vec<ListedVersion>,
    /// Whether the file says now what the last of them says.
    unchanged: bool,
    /// Why there is no text in the file that could be compared.
    unreadable: Option<String>,
}

#[derive(Serialize)]
struct ListedVersion {
    number: u32,
    #[serde(with = "time::serde::rfc3339")]
    since: OffsetDateTime,
}

impl<'d> Listed<'d> {
    fn of(described: &'d Described) -> Self {
        let last = described.versions.last();
        let versions = described.versions.iter();
        Self {
            name: &described.name,
            versions: versions
                .map(|&Version { number, since, .. }| ListedVersion { number, since })
                .collect(),
            unreadable: described.now.as_ref().err().map(ToString::to_string),
            unchanged: last
                .is_some_and(|last| described.now.as_ref().is_ok_and(|now| *now == last.text)),
        }
    }

    fn text(&self) -> String {
        let name = self.name;
        let Some(last) = self.versions.last() else {
            return format!(
                "No run began with the pipeline {name} here yet, and nobody saved it from the browser.\n"
            );
        };
        let mut text = format!("Versions of {name}\n");
        for version in &self.versions {
            let _ = writeln!(text, "  {} since {}", version.number, moment(version.since));
        }
        let _ = if let Some(why) = &self.unreadable {
            writeln!(
                text,
                "{}",
                sentence(&format!("there is no text to compare with them now: {why}"))
            )
        } else if self.unchanged {
            writeln!(text, "The file is version {}.", last.number)
        } else {
            writeln!(
                text,
                "The file has changed since version {}: yw run pipelines diff {name}",
                last.number
            )
        };
        text
    }
}

/// One version with its text, as fields.
#[derive(Serialize)]
struct Told<'d> {
    name: &'d PipelineName,
    #[serde(flatten)]
    version: &'d Version,
}

/// `yw run pipelines diff` as fields.
#[derive(Serialize)]
struct Difference<'d> {
    name: &'d PipelineName,
    from: u32,
    /// None for the file as it is.
    to: Option<u32>,
    places: Vec<Changed<'d>>,
}

#[derive(Serialize)]
struct Changed<'d> {
    from_line: usize,
    to_line: usize,
    lines: Vec<ChangedLine<'d>>,
}

#[derive(Serialize)]
struct ChangedLine<'d> {
    change: &'static str,
    text: &'d str,
}

/// How a line is told apart from the others: in fields, and before it in the text.
const fn in_words(fate: Fate) -> (&'static str, char) {
    match fate {
        Fate::Kept => ("none", ' '),
        Fate::Removed => ("removed", '-'),
        Fate::Added => ("added", '+'),
    }
}

impl<'d> Difference<'d> {
    /// How the texts differ that `from` and `to` name, as fields and as a person reads it.
    fn of(
        described: &'d Described,
        from: Option<u32>,
        to: Option<u32>,
    ) -> Result<(Self, String), Failure> {
        let name = &described.name;
        let (earlier, later) = described.pair(from, to)?;
        let places = compared(&earlier.text, later, AROUND);
        let from = earlier.number;
        let with = to.map_or_else(
            || "the file as it is".to_owned(),
            |to| format!("version {to}"),
        );
        let mut text = if places.is_empty() {
            format!("Version {from} of {name} and {with} say the same.\n")
        } else {
            format!("From version {from} of {name} to {with}\n")
        };
        let mut changed = Vec::new();
        for place in places {
            let _ = writeln!(text, "@@ line {}, now {} @@", place.earlier, place.later);
            let mut lines = Vec::new();
            for (fate, line) in place.lines {
                let (change, mark) = in_words(fate);
                let _ = writeln!(text, "{mark} {line}");
                lines.push(ChangedLine { change, text: line });
            }
            changed.push(Changed {
                from_line: place.earlier,
                to_line: place.later,
                lines,
            });
        }
        let difference = Self {
            name,
            from,
            to,
            places: changed,
        };
        Ok((difference, text))
    }
}

/// Runs `yw run pipelines versions`, which asks neither the server nor the forge.
///
/// # Errors
/// A [`Failure`] outside a checkout, when there is no such pipeline, and when it has no such version.
pub(in crate::commands::run) fn versions(
    name: &PipelineName,
    version: Option<u32>,
    ctx: &Context,
) -> Result<(), Failure> {
    let described = Described::here(name, ctx)?;
    if let Some(number) = version {
        let version = described.version(number)?;
        let told = Told { name, version };
        ctx.printer.show(&told, || version.text.clone());
    } else {
        let listed = Listed::of(&described);
        ctx.printer.show(&listed, || listed.text());
    }
    Ok(())
}

/// Runs `yw run pipelines diff`, which asks neither the server nor the forge.
///
/// # Errors
/// A [`Failure`] outside a checkout, when there is no such pipeline or version, and when the file is to be
/// compared and cannot be read.
pub(in crate::commands::run) fn difference(
    name: &PipelineName,
    from: Option<u32>,
    to: Option<u32>,
    ctx: &Context,
) -> Result<(), Failure> {
    let described = Described::here(name, ctx)?;
    let (difference, text) = Difference::of(&described, from, to)?;
    ctx.printer.show(&difference, || text);
    Ok(())
}

#[cfg(test)]
#[path = "versions_tests.rs"]
mod tests;
