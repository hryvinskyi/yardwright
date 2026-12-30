use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, Subcommand};
use yw_code_graph::{Languages, Limits, View, place_in};
use yw_code_model::adapter::Operation;
use yw_code_model::answer::Continuation;
use yw_code_model::digest::Digest;
use yw_code_model::names::{AdapterId, Language, RelativePath};
use yw_code_model::place::Place;
use yw_code_model::reader::CoverageLevel;
use yw_code_model::snapshot::Revision;
use yw_domain::radar::BranchName;

#[derive(Debug, Subcommand)]
pub enum CodeOperation {
    /// Inspect or maintain the local code graph for this Git checkout.
    #[command(subcommand)]
    Code(CodeCommand),
    /// Show a definition, who uses it, what may run in its place and its tests.
    // A commit is a state by itself here. What a branch changes has a commit and the branch it is on.
    #[command(mut_arg("branch", |branch| branch.conflicts_with("rev")))]
    Explore {
        #[command(flatten)]
        source: Source,
        #[command(flatten)]
        elsewhere: Elsewhere,
        #[command(flatten)]
        walk: Walk,
        /// A name, path:line:byte-column, or a question that contains them. Several names are told with
        /// the ways between them. A sentence without a name lists the definitions whose names fit it best.
        #[arg(required = true)]
        query: Vec<String>,
    },
    /// Show what changed since a commit, and who depends on it.
    Impact {
        /// Git revision to compare against: HEAD without it. With --repo the full name of a published
        /// commit, and without it the one at which the branch left the default branch.
        #[arg(long)]
        base: Option<String>,
        #[command(flatten)]
        source: Source,
        #[command(flatten)]
        elsewhere: Elsewhere,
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
        /// Read every file here, whatever is kept or was restored.
        #[arg(long)]
        force: bool,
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
    /// Publish the graph of a commit for the team: the one at HEAD, as the default branch. An older
    /// commit never replaces a newer one by itself.
    Publish(PublishCode),
    /// List the publications of a repository that have not ended, or give one of them up.
    Publications {
        /// The repository, by its id or the end of its address. Without it, that of the checkout.
        #[arg(long, value_name = "REPOSITORY")]
        repo: Option<String>,
        /// Give this publication up, by its id.
        #[arg(long, value_name = "ID")]
        give_up: Option<Digest>,
    },
    /// Make a published branch stand at an earlier generation that is still kept.
    Back {
        #[arg(value_parser = BranchName::parse)]
        branch: BranchName,
        /// Its number, as yw code catalog lists it.
        generation: u64,
        /// The repository, by its id or the end of its address. Without it, that of the checkout.
        #[arg(long, value_name = "REPOSITORY")]
        repo: Option<String>,
    },
    /// List what is published of the repositories that are open to you. Needs no checkout.
    Catalog,
    /// Take the published commit that this checkout lies on, so that only files are read that differ.
    Restore(RestoreCode),
    /// List the programs outside that this machine allows to answer questions of the code, or allow one.
    Adapters {
        #[command(subcommand)]
        command: Option<AdapterCommand>,
    },
    /// Offer yw_explore and yw_impact, and no other tool, to a trusted client over stdio.
    Mcp,
    /// Hold the answers over a commit against labelled ones, and take the times and the sizes.
    #[command(hide = true)]
    Measure(MeasureCode),
}

#[derive(Debug, Args)]
pub struct MeasureCode {
    /// The file with the commit and the labelled questions.
    pub examples: PathBuf,
    /// How many times every question is asked for the times of its answers, from 1 to 1000.
    #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u16).range(1..=1000))]
    pub runs: u16,
    /// Take in this index of a build of the commit first, in the SCIP format.
    #[arg(long, requires = "manifest")]
    pub scip: Option<PathBuf>,
    /// The manifest that the build wrote beside its index.
    #[arg(long, requires = "scip")]
    pub manifest: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct PublishCode {
    /// The commit. Without it, the one at HEAD.
    #[arg(long, value_name = "REVISION")]
    pub rev: Option<String>,
    /// The branch that the commit is published as. Without it, the default branch.
    #[arg(long, value_name = "BRANCH", value_parser = BranchName::parse)]
    pub target: Option<BranchName>,
    /// How well the files of a language have to be covered to be published: syntax, declared or
    /// semantic.
    #[arg(long, value_name = "LANGUAGE=LEVEL", value_parser = required)]
    pub require: Vec<(Language, CoverageLevel)>,
    /// Publish the texts of the files too. The settings of the repository have to allow it.
    #[arg(long)]
    pub texts: bool,
    /// Replace the published commit although this one does not come after it. A person is asked; a job
    /// names the commit that it replaces.
    #[arg(long, value_name = "PUBLISHED")]
    pub replace: Option<Option<Revision>>,
}

#[derive(Debug, Args)]
pub struct RestoreCode {
    /// Take the published commit that is this one or the last before it. Without it, HEAD.
    #[arg(long, value_name = "REVISION")]
    pub rev: Option<String>,
    /// Look among the published commits of this branch. Without it, the default branch.
    #[arg(long, value_name = "BRANCH", value_parser = BranchName::parse)]
    pub target: Option<BranchName>,
}

/// Where a question is asked that is not about this checkout.
#[derive(Debug, Args)]
pub struct Elsewhere {
    /// Ask the server about the published code of this repository, by its id or the end of its address.
    /// Needs no checkout.
    #[arg(long, value_name = "REPOSITORY", conflicts_with_all = ["staged", "verify", "seconds"])]
    pub repo: Option<String>,
    /// With --repo, the published branch. What a branch changes needs it; a definition is looked up on
    /// the default branch without it.
    #[arg(long, value_name = "BRANCH", requires = "repo",
        value_parser = BranchName::parse)]
    pub branch: Option<BranchName>,
    /// With --repo, go on into every other repository that you read, at its default branch. Those that are
    /// named with a commit are read at that published commit, and the others all the same.
    #[arg(long, value_name = "all|REPOSITORY@COMMIT,…", requires = "repo")]
    pub across: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum AdapterCommand {
    /// Allow a program, or the new file of one that is allowed. Asks a person at a terminal, and starts
    /// the program once to hear what it can do.
    Allow(AllowAdapter),
}

#[derive(Debug, Args)]
pub struct AllowAdapter {
    /// What the program is called here.
    pub id: AdapterId,
    /// Its file, as an absolute path that is no link. Without it, the one that is allowed already.
    #[arg(long, value_name = "FILE")]
    pub program: Option<PathBuf>,
    /// It speaks the language server protocol and not the contract of yw.
    #[arg(long = "language-server")]
    pub is_language_server: bool,
    /// A language that it is asked about. Without any, those that it says it knows.
    #[arg(long = "language", value_name = "LANGUAGE")]
    pub languages: Vec<Language>,
    /// What it is used for: facts, definition, references, implementations, consumers or overview.
    /// Without any, all that it says it can do.
    #[arg(long = "operation", value_name = "OPERATION", value_parser = operation)]
    pub operations: Vec<Operation>,
    /// An ending of the files of a language that yw does not read by itself, without the dot.
    #[arg(long = "ending", value_name = "ENDING")]
    pub endings: Vec<String>,
    /// An argument that it is started with. Name a script by its absolute path.
    #[arg(long = "argument", value_name = "TEXT", allow_hyphen_values = true)]
    pub arguments: Vec<String>,
    /// The name of a variable that it gets beside PATH and HOME.
    #[arg(long = "environment", value_name = "NAME")]
    pub environment: Vec<String>,
    /// Put it before everything else that does the same for the same language.
    #[arg(long)]
    pub prefer: bool,
    /// Let it run code of this repository, whatever branch is checked out. A language server needs that.
    /// Any other program is started in the checkout then, and otherwise in the directory of its file.
    #[arg(long)]
    pub trust_checkout: bool,
}

#[derive(Debug, Args)]
pub struct Source {
    /// Read a specific commit. With --repo, the full name of a published one.
    #[arg(long, conflicts_with = "staged", value_name = "REVISION")]
    rev: Option<String>,
    /// Read the Git index, including staged edits.
    #[arg(long)]
    staged: bool,
}
impl Source {
    pub fn revision(&self) -> Option<&str> {
        self.rev.as_deref()
    }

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
    /// Ask the programs that yw code adapters lists about what the code leaves open. Waiting for them
    /// is not counted in --time.
    #[arg(long)]
    pub verify: bool,
    #[command(flatten)]
    pub time: Time,
}
impl Walk {
    pub fn limits(&self) -> Limits {
        Limits {
            depth: self.depth.into(),
            limit: self.limit.into(),
            ..Limits::default()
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

fn operation(text: &str) -> Result<Operation, String> {
    Operation::named(text).ok_or_else(|| {
        let names = Operation::ALL.map(Operation::name);
        format!("the operations are {}", names.join(", "))
    })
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
        let (path, place) = place_in(text).ok_or_else(form)?;
        Ok(Self { path, place })
    }
}
