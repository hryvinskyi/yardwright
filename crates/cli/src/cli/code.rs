use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, Subcommand};
use yw_code_graph::{Languages, Limits, View};
use yw_code_model::answer::Continuation;
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::place::Place;
use yw_code_model::reader::CoverageLevel;

#[derive(Debug, Subcommand)]
pub enum CodeOperation {
    /// Inspect or maintain the local code graph for this Git checkout.
    #[command(subcommand)]
    Code(CodeCommand),
    /// Show a definition, who uses it, what may run in its place and its tests.
    Explore {
        #[command(flatten)]
        source: Source,
        #[command(flatten)]
        walk: Walk,
        /// A name, path:line:byte-column, or a question that contains them. Several names are told with
        /// the ways between them.
        #[arg(required = true)]
        query: Vec<String>,
    },
    /// Show what changed since a commit, and who depends on it.
    Impact {
        /// Git revision to compare against.
        #[arg(long, default_value = "HEAD")]
        base: String,
        #[command(flatten)]
        source: Source,
        #[command(flatten)]
        walk: Walk,
    },
}

#[derive(Debug, Subcommand)]
pub enum CodeCommand {
    /// Show what would be read, by which adapter, and what to expect of it. Writes nothing.
    Census(Source),
    /// Rebuild the selected view, including unchanged files.
    Index(Source),
    /// Refresh the selected view and reuse unchanged files.
    Sync {
        #[command(flatten)]
        source: Source,
        /// How well the files of a language have to be covered: syntax, declared or semantic. When a
        /// file falls short, it is named and the exit status is 1.
        #[arg(long, value_name = "LANGUAGE=LEVEL", value_parser = required)]
        require: Vec<(Language, CoverageLevel)>,
    },
    /// Show what is kept of the selected view, whether it is current, and what is not known.
    Status(Source),
    /// Keep only this view and compact the cache. Drops other cached views and their SCIP data.
    Prune(Source),
    /// Show which types the value at a place may have, and what says so.
    Type {
        #[command(flatten)]
        source: Source,
        #[command(flatten)]
        time: Time,
        /// The place, as path:line:byte-column.
        #[arg(value_parser = Position::parse)]
        at: Position,
    },
    /// Compare the functions and methods cited in a JSON list against a reviewed commit.
    CheckAnchors {
        references: PathBuf,
        /// Git revision used when the references were reviewed.
        #[arg(long)]
        base: String,
        #[command(flatten)]
        source: Source,
    },
    /// Verify a SCIP file against a build manifest and use its resolved occurrences at that commit.
    ImportScip {
        artifact: PathBuf,
        #[arg(long)]
        manifest: PathBuf,
    },
    /// Verify an LCOV report against a build manifest and tell which tests ran a definition.
    ImportCoverage {
        report: PathBuf,
        #[arg(long)]
        manifest: PathBuf,
    },
    /// Offer local yw_explore and yw_impact tools to a trusted client over stdio.
    Mcp,
}

#[derive(Debug, Args)]
pub struct Source {
    /// Read a specific commit.
    #[arg(long, conflicts_with = "staged", value_name = "REVISION")]
    rev: Option<String>,
    /// Read the Git index, including staged edits.
    #[arg(long)]
    staged: bool,
}
impl Source {
    pub fn view(self) -> View {
        if let Some(rev) = self.rev {
            View::Revision(rev)
        } else if self.staged {
            View::Staged
        } else {
            View::Working
        }
    }
}
#[derive(Debug, Args)]
pub struct Walk {
    /// How many steps away from the start are shown, from 0 to 8.
    #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u16).range(0..=8))]
    depth: u16,
    /// How many definitions one part of the answer holds, from 1 to 200.
    #[arg(long, default_value_t = 40, value_parser = clap::value_parser!(u16).range(1..=200))]
    limit: u16,
    /// Go on where an answer ended, with the text that it gave.
    #[arg(long = "continue", value_name = "TEXT")]
    more: Option<String>,
    /// Leave out the code of the definitions.
    #[arg(long)]
    no_text: bool,
    #[command(flatten)]
    pub time: Time,
}
impl Walk {
    pub fn limits(&self) -> Limits {
        Limits {
            depth: self.depth.into(),
            limit: self.limit.into(),
        }
    }

    pub fn more(&self) -> Option<Continuation> {
        self.more.clone().map(Continuation::from)
    }

    pub const fn has_texts(&self) -> bool {
        !self.no_text
    }
}

#[derive(Debug, Args)]
pub struct Time {
    /// How many seconds the question is worked on, from 1 to 600. Reading changed files is not counted.
    #[arg(long = "time", value_name = "SECONDS", default_value_t = 3,
        value_parser = clap::value_parser!(u64).range(1..=600))]
    seconds: u64,
}
impl Time {
    pub const fn most(&self) -> Duration {
        Duration::from_secs(self.seconds)
    }
}

fn required(text: &str) -> Result<(Language, CoverageLevel), String> {
    let form = || "give a language and a level, as in rust=semantic".to_owned();
    let (language, level) = text.split_once('=').ok_or_else(form)?;
    let level = match level {
        "syntax" => CoverageLevel::Syntax,
        "declared" => CoverageLevel::Declared,
        "semantic" => CoverageLevel::Semantic,
        _ => return Err("the level is syntax, declared or semantic".to_owned()),
    };
    let language = Language::parse(language).map_err(|error| error.to_string())?;
    let languages = Languages::standard().census().languages;
    if !languages.iter().any(|known| known.language == language) {
        return Err(format!(
            "no adapter reads {language}: yw code census lists the languages"
        ));
    }
    Ok((language, level))
}

/// A place in a file of the checkout.
#[derive(Debug, Clone)]
pub struct Position {
    pub path: RelativePath,
    pub place: Place,
}
impl Position {
    fn parse(text: &str) -> Result<Self, String> {
        let form = || "give the place as path:line:column, as in src/lib.rs:12:5".to_owned();
        let mut parts = text.rsplitn(3, ':');
        let mut number = || {
            parts
                .next()?
                .parse::<u32>()
                .ok()
                .filter(|number| *number > 0)
        };
        let (column, line) = (number().ok_or_else(form)?, number().ok_or_else(form)?);
        let path = parts.next().and_then(|path| RelativePath::parse(path).ok());
        Ok(Self {
            path: path.ok_or_else(form)?,
            place: Place { line, column },
        })
    }
}
