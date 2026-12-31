//! The file that leads whoever works in a repository to its project on a server.

use std::fs;

use serde::Serialize;
use yw_client::checkout::{Checkout, CheckoutConfig};
use yw_domain::run::story::{plain_line, seen_text};

use super::super::try_out::WorkTree;
use crate::cli::InitArgs;
use crate::context::Context;
use crate::failure::{Failure, sentence};

/// What becomes of the file that a person asks for.
pub(super) enum ProjectFile {
    New {
        tree: WorkTree,
        config: CheckoutConfig,
    },
    /// The one that governs here already, which stays as it is.
    There {
        checkout: Checkout,
        says_the_same: bool,
    },
}

/// The file as a program reads of it.
#[derive(Serialize)]
pub(super) struct ShownFile<'a> {
    file: String,
    server: &'a str,
    project: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    repo: Option<&'a str>,
    is_new: bool,
}

impl ProjectFile {
    /// The file that `args` ask for; `None` when they ask for none.
    ///
    /// # Errors
    /// A [`Failure`] when the file that governs here cannot be read, outside a repository, and when something
    /// that is no file has its name.
    pub(super) fn asked(args: &InitArgs, ctx: &Context) -> Result<Option<Self>, Failure> {
        let (Some(server), Some(project)) = (&args.server, &args.project) else {
            return Ok(None);
        };
        let config = CheckoutConfig {
            server: server.clone(),
            project: project.clone(),
            repo: args.repo.clone(),
            ignored: Vec::new(),
        };
        if let Some(checkout) = ctx.checkout()? {
            let there = checkout.config();
            let says_the_same = (&there.server, &there.project, &there.repo)
                == (&config.server, &config.project, &config.repo);
            return Ok(Some(Self::There {
                checkout,
                says_the_same,
            }));
        }
        let tree = WorkTree::around(&ctx.cwd).ok_or_else(|| {
            let why = format!("{} is in no work tree of a repository.", ctx.cwd.display());
            Failure::config("not_a_repository", why)
        })?;
        let file = tree.settings_file();
        if fs::symlink_metadata(&file).is_ok() {
            let why =
                "is there and holds nothing that yw can read, such as a link that leads nowhere";
            let why = format!(
                "{} {why}. Nothing was written: remove it first.",
                file.display()
            );
            return Err(Failure::config("project_file_in_the_way", why));
        }
        Ok(Some(Self::New { tree, config }))
    }

    pub(super) fn shown(&self) -> ShownFile<'_> {
        let (file, config) = match self {
            Self::New { tree, config } => (tree.settings_file(), config),
            Self::There { checkout, .. } => (checkout.file().to_owned(), checkout.config()),
        };
        ShownFile {
            file: file.display().to_string(),
            server: config.server.as_str(),
            project: config.project.as_str(),
            repo: config.repo.as_ref().map(|repo| repo.as_str()),
            is_new: matches!(self, Self::New { .. }),
        }
    }

    /// What is about to be written; nothing when it is there.
    pub(super) fn text(&self) -> Option<String> {
        let Self::New { tree, config } = self else {
            return None;
        };
        let file = tree.settings_file();
        let text = config.text();
        let lines = text
            .lines()
            .map(|line| format!("\n  + {}", plain_line(line)));
        let lines: String = lines.collect();
        Some(seen_text(&format!(
            "This goes into {}, for everybody who works in the repository:{lines}",
            file.display()
        )))
    }

    /// Writes it, unless one is there.
    ///
    /// # Errors
    /// A [`Failure`] when it cannot be written, or came to be there since.
    pub(super) fn write(&self) -> Result<(), Failure> {
        let Self::New { tree, config } = self else {
            return Ok(());
        };
        tree.write_settings(&config.text()).map_err(|error| {
            let file = tree.settings_file();
            let why = format!("{} was not written: {error}", file.display());
            Failure::config("project_file_not_written", sentence(&why))
        })
    }

    /// What became of it.
    pub(super) fn done(&self) -> String {
        let said = match self {
            Self::New { tree, .. } => format!(
                "Written to {}. Commit it, for yw commits nothing, and sign in with yw login.",
                tree.settings_file().display()
            ),
            Self::There {
                checkout,
                says_the_same: true,
            } => format!("{} says so already.", checkout.file().display()),
            Self::There {
                checkout,
                says_the_same: false,
            } => {
                let config = checkout.config();
                let repo = config.repo.as_ref();
                let repo = repo.map_or_else(
                    || "no repository of it".to_owned(),
                    |repo| format!("the repository {}", repo.as_str()),
                );
                format!(
                    "{} stays as it is: it names the project {} on {} already, and {repo}. Whoever works here \
                     follows it, so change it by hand if it is wrong.",
                    checkout.file().display(),
                    config.project,
                    config.server
                )
            }
        };
        seen_text(&said)
    }
}
