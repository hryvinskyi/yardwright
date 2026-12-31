//! What people and programs outside this repository rely on, read out of the code.
//!
//! [`FILE`] lists the keys of the files a person writes, what the programs of a project print and are asked,
//! the routes of the API with what each takes, what the API answers and the codes of its
//! refusals, the tools of agents and the exit statuses of `yw`. It is
//! rendered from the declarations themselves, so a change to one of them is a change to
//! that file, and nobody makes it without seeing that somebody else's program may stop working.
//!
//! Each of [`PAGES`] tells people what the keys of a file say, in the words of their declarations.

mod answers;
mod described;
mod keys;
mod pages;
mod program;
mod refusals;
mod routes;
mod said;
mod source;

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

use described::Page;
use keys::{Form, Words};
use source::Source;

/// The rendered file, relative to the repository's root.
pub const FILE: &str = "docs/surface.txt";
/// The pages of the keys.
pub const PAGES: [Page; 3] = [pages::RUN, pages::RELEASE, pages::COMPARISON];

const HEADER: &str = "\
What people and programs outside this repository rely on. It is rendered from the code by
`cargo xtask surface` and is not edited by hand. A line that goes away, a key that becomes required, or one
of an answer that may now be absent or null, breaks a file or a program somebody has.
";

/// The names of all files that are rendered.
pub fn files() -> String {
    let [first @ .., last] = PAGES.map(|page| page.file);
    format!("{FILE}, {} and {last}", first.join(", "))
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
}

/// One part of the surface: its title and its lines.
struct Part {
    title: &'static str,
    lines: BTreeSet<String>,
}

/// Renders the surface into [`FILE`] and [`PAGES`], and answers what changed in them.
///
/// # Errors
/// [`SurfaceError`] when the code cannot be read or a file cannot be written.
pub fn write(root: &Path) -> Result<Vec<Change>, SurfaceError> {
    let compared = compare(root)?;
    for (file, rendered) in compared.files {
        let path = root.join(file);
        fs::write(&path, rendered).map_err(|error| SurfaceError::File { path, error })?;
    }
    Ok(compared.changes)
}

/// How the code differs from [`FILE`] and [`PAGES`].
///
/// # Errors
/// [`SurfaceError`] when the code or a file cannot be read.
pub fn changes(root: &Path) -> Result<Vec<Change>, SurfaceError> {
    Ok(compare(root)?.changes)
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
        if held(root, page.file)? != rendered {
            changes.push(Change::Page {
                page: page.file,
                of: page.of,
            });
        }
        files.push((page.file, rendered));
    }
    Ok(Compared { changes, files })
}

/// What a rendered file holds: nothing when there is none.
fn held(root: &Path, file: &str) -> Result<String, SurfaceError> {
    let path = root.join(file);
    match fs::read_to_string(&path) {
        Ok(held) => Ok(held),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(SurfaceError::File { path, error }),
    }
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
        &["crates/app/src", "crates/domain/src", "crates/search/src"],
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
            "crates/domain/src",
        ],
    )?;
    let agents = Source::read(root, &["crates/cli/src/mcp", "crates/domain/src"])?;
    let program = Source::read(root, &["crates/cli/src/failure.rs"])?;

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

    let mut comparison = keys::keys(written.comparison, &[Form::new("", "File")], &Words::new())?;
    let contract = written.comparison.number_of("ComparisonFile", "CONTRACT")?;
    comparison.insert(format!("contract = {contract} (required)"));

    let mut codes = refusals::codes(&refused, &["AppError", "SearchError"])?;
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
                &[&["extension", "check"], &["extension", "publication"]],
            )?,
        },
        Part {
            title: "what an extension answers",
            lines: keys::keys(
                &extension,
                &[
                    Form::new("", "Said"),
                    Form::new("publish::", "PublishSaid"),
                    Form::new("published::", "PublishedSaid"),
                ],
                &Words::new(),
            )?,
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
    ])
}

fn render(parts: &[Part]) -> String {
    let mut text = HEADER.to_owned();
    for part in parts {
        text.push_str(&format!("\n[{}]\n", part.title));
        for line in &part.lines {
            text.push_str(line);
            text.push('\n');
        }
    }
    text
}

/// The lines that only one of the two texts has, each with the part it is in.
fn between(held: &str, rendered: &str) -> Vec<Change> {
    let (held, rendered) = (lines(held), lines(rendered));
    let gone = held.difference(&rendered).cloned();
    let new = rendered.difference(&held).cloned();
    gone.map(|(part, line)| Change::Gone { part, line })
        .chain(new.map(|(part, line)| Change::New { part, line }))
        .collect()
}

/// The lines of a rendered text, each with the part it is in. What stands before the first part is of
/// none.
fn lines(text: &str) -> BTreeSet<(String, String)> {
    let mut part = "the introduction".to_owned();
    let mut lines = BTreeSet::new();
    for line in text.lines().filter(|line| !line.is_empty()) {
        match line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            Some(title) => part = title.to_owned(),
            None => {
                lines.insert((part.clone(), line.to_owned()));
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_went_and_one_that_came_are_each_named_with_their_part() {
        let part = |title, lines: &[&str]| Part {
            title,
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
        };
        let held = render(&[
            part("files", &["name", "size"]),
            part("codes", &["name", "held"]),
        ]);
        let now = render(&[
            part("files", &["name", "size (required)"]),
            part("codes", &["held"]),
        ]);
        let told: Vec<String> = between(&held, &now)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            told,
            [
                "gone from codes: name",
                "gone from files: size",
                "new in files: size (required)",
            ]
        );
        assert_eq!(between(&held, &held), []);
    }
}
