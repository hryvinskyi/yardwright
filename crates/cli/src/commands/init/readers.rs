//! The extensions that a person has look at the project too.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

use yw_discovery::Told;
use yw_extension::Operation;
use yw_run_local::{LookByHand, LookSaid, ProjectFiles, ProjectShown};

use super::super::extension::{found, not_called, tell_errors, unfit};
use super::super::stop_signals::{signals, stopped};
use crate::context::Context;
use crate::failure::Failure;

/// How long an extension may look at the project.
const TIME: Duration = Duration::from_secs(30);

/// An extension that was asked.
pub(super) struct Reader {
    pub(super) id: String,
    pub(super) version: String,
    pub(super) said: Said,
    /// The beginning of what it printed beside its answer.
    pub(super) errors: String,
}

/// What it said.
pub(super) enum Said {
    /// Of so many components and commands.
    Told { components: usize, commands: usize },
    /// Nothing, and why.
    Nothing(String),
}

/// Has the extensions with these `manifests` look at the project with these `files`, one after another: what
/// they told, and how each of them answered. One that gives no answer stops nothing.
///
/// # Errors
/// A [`Failure`] when one of them cannot be used, before any is asked, and when the person stops it.
pub(super) fn ask(
    manifests: &[PathBuf],
    files: &ProjectFiles,
    ctx: &Context,
) -> Result<(Vec<Told>, Vec<Reader>), Failure> {
    if manifests.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let project = ProjectShown::new(files).map_err(|why| not_called(&why))?;
    let mut ids = BTreeSet::new();
    let mut installed = Vec::new();
    for manifest in manifests {
        let one = found(manifest, &[Operation::Discover], project.barred())?;
        if !ids.insert(one.id().to_string()) {
            let why = format!("the extension '{}' is named twice", one.id());
            return Err(unfit(&why));
        }
        installed.push(one);
    }
    let terminal = |name: &str| ctx.var(name).map(OsString::from);
    let (stop, heard) = signals();
    let by = LookByHand {
        time: TIME,
        terminal: &terminal,
        stop: &stop,
    };
    let mut told = Vec::new();
    let mut readers = Vec::new();
    for one in installed {
        let looked = project.ask(&one, &by);
        let said = match looked.said {
            LookSaid::Told(answer) => {
                let said = Said::Told {
                    components: answer.components.len(),
                    commands: answer.commands.len(),
                };
                told.push(answer);
                said
            }
            LookSaid::Nothing(why) => Said::Nothing(why),
            LookSaid::Stopped => return Err(stopped()),
        };
        tell_errors(one.id().as_str(), &looked.errors, ctx.printer);
        readers.push(Reader {
            id: one.id().to_string(),
            version: one.version().to_string(),
            said,
            errors: looked.errors,
        });
    }
    heard.give_back();
    if stop.load(Ordering::SeqCst) {
        return Err(stopped());
    }
    Ok((told, readers))
}
