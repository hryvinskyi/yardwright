//! What people and programs outside this repository rely on, read out of the code.
//!
//! [`FILE`] lists the keys of the files a person writes, what the programs of a project print and are asked,
//! the routes of the API with what each takes, what the API answers and the codes of its
//! refusals, the tools of agents and the exit statuses of `yw`. It is
//! rendered from the declarations themselves, so a change to one of them is a change to
//! that file, and nobody makes it without seeing that somebody else's program may stop working.
//!
//! Each of [`PAGES`] tells people what the keys of a file say, in the words of their declarations. The files in
//! [`SCHEMAS`] tell the programs of whoever writes an extension the same of what goes between it and yw.

mod answers;
mod described;
mod keys;
mod pages;
mod program;
mod refusals;
mod routes;
mod said;
mod schemas;
mod source;
mod upkeep;

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

use described::Page;
use keys::{Form, Words};
use source::Source;
use upkeep::{between, held, render, stale};
pub use upkeep::{changes, write};

/// The rendered file, relative to the repository's root.
pub const FILE: &str = "docs/surface.txt";
/// The pages of the keys.
pub const PAGES: [Page; 3] = [pages::RUN, pages::RELEASE, pages::COMPARISON];

/// The folder of the schemas.
pub const SCHEMAS: &str = "docs/schemas";

/// The names of all files that are rendered.
pub fn files() -> String {
    let pages = PAGES.map(|page| page.file);
    format!("{FILE}, {} and {SCHEMAS}/", pages.join(", "))
}

/// Why the surface could not be read out of the code.
#[derive(Debug, Error)]
pub enum SurfaceError {
    /// A file could not be read or written.
    #[error("{}: {error}", path.display())]
    File {
        /// The file.
        path: PathBuf,
        /// What the system said.
        #[source]
        error: io::Error,
    },
    /// A file is not Rust.
    #[error("{}: {error}", path.display())]
    NotRust {
        /// The file.
        path: PathBuf,
        /// What the parser said.
        #[source]
        error: syn::Error,
    },
    /// The code has no such declaration where it is looked for.
    #[error(
        "there is no {0} where the surface is read from; say in xtask/src/surface.rs where it is"
    )]
    Missing(String),
    /// Two declarations have the name.
    #[error("there are two declarations of {0} where the surface is read from")]
    Twice(String),
    /// A declaration is written in a way that is not read here.
    #[error(
        "{0} is written in a way that cargo xtask surface does not read; teach it in xtask/src/surface/"
    )]
    Unread(String),
    /// A key or a table that a person writes has no documentation.
    #[error(
        "{0} is not described; say in a doc comment on it what a person has to know to write it"
    )]
    Undescribed(String),
}

/// One line that the code and the file do not both have.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Error)]
pub enum Change {
    /// The code no longer has it.
    #[error("gone from {part}: {line}")]
    Gone {
        /// The part of the surface.
        part: String,
        /// The line.
        line: String,
    },
    /// The file does not have it.
    #[error("new in {part}: {line}")]
    New {
        /// The part of the surface.
        part: String,
        /// The line.
        line: String,
    },
    /// A page does not tell of the keys of a file what the code does.
    #[error("{page} tells of the keys of {of} in other words than the code")]
    Page {
        /// The page.
        page: &'static str,
        /// The file with the keys.
        of: &'static str,
    },
    /// A schema has another form than the code reads or writes.
    #[error("{0} describes another form than the code has")]
    Schema(&'static str),
}

/// One part of the surface: its title and its lines.
struct Part {
    title: &'static str,
    lines: BTreeSet<String>,
}

/// What the code renders, and how the files differ from it.
struct Compared {
    changes: Vec<Change>,
    /// Each file with what it is to hold.
    files: Vec<(&'static str, String)>,
}

fn compare(root: &Path) -> Result<Compared, SurfaceError> {
    let run = Source::read(
        root,
        &[
            "crates/run-local/src/settings.rs",
            "crates/run-local/src/settings",
            "crates/extension/src/needs.rs",
        ],
    )?;
    let release = Source::read(
        root,
        &[
            "crates/run-local/src/candidate/scenario.rs",
            "crates/run-local/src/candidate/publication.rs",
        ],
    )?;
    let comparison = Source::read(root, &["crates/run-local/src/comparison/file.rs"])?;
    let written = Written {
        run: &run,
        release: &release,
        comparison: &comparison,
    };
    let surface = render(&read(root, &written)?);
    let mut changes = between(&held(root, FILE)?, &surface);
    let mut files = vec![(FILE, surface)];
    for (page, source) in PAGES.iter().zip([&run, &release, &comparison]) {
        let rendered = page.rendered(source)?;
        let change = Change::Page {
            page: page.file,
            of: page.of,
        };
        changes.extend(stale(&held(root, page.file)?, &rendered, change));
        files.push((page.file, rendered));
    }
    for (file, rendered) in schemas::rendered() {
        changes.extend(stale(&held(root, file)?, &rendered, Change::Schema(file)));
        files.push((file, rendered));
    }
    Ok(Compared { changes, files })
}

/// The declarations of the files that have pages.
struct Written<'a> {
    run: &'a Source,
    release: &'a Source,
    comparison: &'a Source,
}

fn read(root: &Path, written: &Written<'_>) -> Result<Vec<Part>, SurfaceError> {
    let pipelines = Source::read(
        root,
        &[
            "crates/run-local/src/pipelines.rs",
            "crates/run/src/pipeline.rs",
        ],
    )?;
    let refused = Source::read(
        root,
        &[
            "crates/app/src",
            "crates/code-team/src",
            "crates/domain/src",
            "crates/search/src",
        ],
    )?;
    let server = Source::read(root, &["crates/server/src"])?;
    let api = Source::read(
        root,
        &[
            "crates/server/src/http.rs",
            "crates/server/src/versions.rs",
            "crates/server/src/routes",
            "crates/server/src/views.rs",
            "crates/server/src/views",
            "crates/app/src",
            "crates/code-model/src",
            "crates/code-team/src",
            "crates/domain/src",
        ],
    )?;
    let agents = Source::read(root, &["crates/cli/src/mcp", "crates/domain/src"])?;
    let program = Source::read(
        root,
        &[
            "crates/cli/src/failure.rs",
            "crates/cli/src/commands/extension/came.rs",
            "crates/cli/src/commands/extension/on_cases.rs",
        ],
    )?;

    let mut pipeline = keys::keys(
        &pipelines,
        &[
            Form::new("", "Described"),
            Form::new("steps[].", "StepFields"),
        ],
        &Words::from([("steps[].does", pipelines.texts_of("Does"))]),
    )?;
    let contract = pipelines.number_of("Pipeline", "CONTRACT")?;
    pipeline.insert(format!("contract = {contract} (required)"));

    let listed = Source::read(root, &["crates/run-local/src/candidate/source.rs"])?;
    let extension = Source::read(root, &["crates/extension/src"])?;
    let mut manifest = keys::keys(
        &extension,
        &[
            Form::new("", "Described"),
            Form::new("settings.<name>.", "SettingRule"),
        ],
        &Words::new(),
    )?;
    let contract = extension.number_named("CONTRACT")?;
    manifest.insert(format!("contract = {contract} (required)"));

    let cases = Source::read(root, &["crates/extension-stand/src/cases.rs"])?;
    let mut tried = keys::keys(&cases, &[Form::new("", "File")], &Words::new())?;
    tried.remove("contract (required)");
    let contract = cases.number_named("CONTRACT")?;
    tried.insert(format!("contract = {contract} (required)"));

    let mut comparison = keys::keys(written.comparison, &[Form::new("", "File")], &Words::new())?;
    let contract = written.comparison.number_of("ComparisonFile", "CONTRACT")?;
    comparison.insert(format!("contract = {contract} (required)"));

    let mut codes = refusals::codes(&refused, &["AppError", "CodeError", "SearchError"])?;
    codes.extend(refusals::codes_of_answers(&server)?);
    Ok(vec![
        Part {
            title: "run.toml",
            lines: keys::keys(
                written.run,
                &[
                    Form::new("", "File"),
                    Form::new("run.pipelines[].", "LabelledPipeline"),
                ],
                &Words::new(),
            )?,
        },
        Part {
            title: "release.toml",
            lines: keys::keys(written.release, &[Form::new("", "File")], &Words::new())?,
        },
        Part {
            title: "comparison.toml",
            lines: comparison,
        },
        Part {
            title: "what the command prints that lists changes",
            lines: keys::keys(
                &listed,
                &[Form::new("", "Answer"), Form::new("changes[].", "Row")],
                &Words::new(),
            )?,
        },
        Part {
            title: "the file of a pipeline",
            lines: pipeline,
        },
        Part {
            title: "the manifest of an extension",
            lines: manifest,
        },
        Part {
            title: "what an extension is asked",
            lines: answers::answers(
                &extension,
                &[
                    &["extension", "check"],
                    &["extension", "discovery"],
                    &["extension", "publication"],
                ],
            )?,
        },
        Part {
            title: "what an extension answers",
            lines: keys::keys(
                &extension,
                &[
                    Form::new("", "Said"),
                    Form::new("discover::", "DiscoverAnswer"),
                    Form::new("publish::", "PublishSaid"),
                    Form::new("published::", "PublishedSaid"),
                ],
                &Words::new(),
            )?,
        },
        Part {
            title: "the cases of an extension",
            lines: tried,
        },
        Part {
            title: "the routes of the API",
            lines: routes::routes(&server)?,
        },
        Part {
            title: "what the API takes",
            lines: routes::requests(&api)?,
        },
        Part {
            title: "what the API answers",
            lines: answers::answers(&api, &[&["server", "routes"], &["server", "views"]])?,
        },
        Part {
            title: "the codes of refusals",
            lines: codes,
        },
        Part {
            title: "the tools of agents",
            lines: program::tools(&agents, "Tools")?,
        },
        Part {
            title: "the exit statuses of yw",
            lines: program::statuses(&program, "Failure", "exit_code")?,
        },
        Part {
            title: "what the exit status of a call by hand of an extension says",
            lines: program::statuses(&program, "Judgement", "exit_code")?,
        },
        Part {
            title: "what the exit status of a test of an extension says",
            lines: program::statuses(&program, "Tested", "exit_code")?,
        },
    ])
}
