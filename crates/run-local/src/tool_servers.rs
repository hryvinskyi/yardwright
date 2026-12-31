//! The tool servers of an agent, as they are started on this machine.

use std::env::split_paths;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use thiserror::Error;

use yw_domain::run::tools::{ServerIs, ServerProgram, ToolServer, ToolServerName, ToolsFault};

use crate::programs::program_in;

/// Why a tool server is not started: its agent could have written what is started in its place.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("the tool server {server} cannot be started: {why}")]
pub(crate) struct NoPath {
    server: ToolServerName,
    why: WhyNoPath,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
enum WhyNoPath {
    #[error("the whole path of its program or of a file among its arguments cannot be used: {0}")]
    Unusable(ToolsFault),
    #[error(
        "no directory that PATH names by its whole path has its program, and a relative or empty part of \
         PATH leads into the tree of the run, where its agent can write; put the program into a directory \
         that PATH names by its whole path or, for a new run, write the whole path of the program into \
         `command`"
    )]
    InTree,
}

impl From<ToolsFault> for WhyNoPath {
    fn from(why: ToolsFault) -> Self {
        Self::Unusable(why)
    }
}

/// The `servers` with every program, and every argument that names a file of the `checkout`, named by its
/// whole path. The tree of a run has files of the same names, and its agent can write over them: the server
/// would then be the agent's own, at work outside its limits. A name alone is looked for on `path`, that of
/// the agent's environment. One that is not found there stays as it is, and the agent works without the
/// server.
///
/// # Errors
/// [`NoPath`] for a whole path that would not reach the file as it is, and for a name that only the tree
/// could have.
pub(crate) fn from_checkout(
    servers: &[ToolServer],
    checkout: &Path,
    path: Option<&OsStr>,
) -> Result<Vec<ToolServer>, NoPath> {
    let servers = servers.iter().map(|server| {
        let is = match &server.is {
            ServerIs::Program(program) => {
                let whole = whole(program, checkout, path).map_err(|why| {
                    let server = server.name.clone();
                    NoPath { server, why }
                })?;
                ServerIs::Program(whole)
            }
            ServerIs::Address(_) => server.is.clone(),
        };
        let name = server.name.clone();
        Ok(ToolServer { name, is })
    });
    servers.collect()
}

fn whole(
    program: &ServerProgram,
    checkout: &Path,
    path: Option<&OsStr>,
) -> Result<ServerProgram, WhyNoPath> {
    let command = program.command();
    let command = if command.contains('/') {
        // A whole path stays one: joining it leaves the checkout out.
        text(&checkout.join(command))?
    } else {
        match on_path(command, path)? {
            Some(found) => text(&found)?,
            None => command.to_owned(),
        }
    };
    let arguments = program.arguments().iter().map(|argument| {
        if names_a_file(argument, checkout) {
            text(&checkout.join(argument))
        } else {
            Ok(argument.clone())
        }
    });
    let arguments = arguments.collect::<Result<_, _>>()?;
    let whole = ServerProgram::parse(command, arguments);
    whole.map_err(|refused| refused.why.into())
}

/// The program `command` in a directory that `path` names by its whole path. Any other part of `path` begins
/// where the program is started, which is the tree of the run.
fn on_path(command: &str, path: Option<&OsStr>) -> Result<Option<PathBuf>, WhyNoPath> {
    let directories = path.into_iter().flat_map(split_paths);
    let (whole, in_tree): (Vec<_>, Vec<_>) = directories.partition(|part| part.is_absolute());
    match program_in(whole, command) {
        None if !in_tree.is_empty() => Err(WhyNoPath::InTree),
        found => Ok(found),
    }
}

/// Whether `argument` is the relative path of a file of the `checkout`. A plain word can be a file there too,
/// and is more likely what the program is told to do.
fn names_a_file(argument: &str, checkout: &Path) -> bool {
    argument.contains(['/', '.']) && !argument.starts_with('/') && checkout.join(argument).is_file()
}

/// The `path` without the parts that lead nowhere, as text.
fn text(path: &Path) -> Result<String, ToolsFault> {
    let path: PathBuf = path.components().collect();
    let text = path.into_os_string().into_string();
    text.map_err(|_| ToolsFault::Character)
}

#[cfg(test)]
#[path = "tool_servers_tests.rs"]
mod tests;
