//! The tool servers of an agent, as they are started on this machine.

use std::path::{Path, PathBuf};

use thiserror::Error;

use yw_domain::run::tools::{ServerIs, ServerProgram, ToolServer, ToolServerName, ToolsFault};

/// Why the program of a tool server cannot be started by a path from the checkout.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("the whole path of the program of the tool server {server} cannot be used: {why}")]
pub(crate) struct NoPath {
    server: ToolServerName,
    why: ToolsFault,
}

/// The `servers` with the programs that are named by a path from the `checkout` named by their whole
/// path. The tree of a run has files of the same names, and its agent can write over them: the program
/// would then be the agent's own, at work outside its limits.
///
/// # Errors
/// [`NoPath`] for a checkout whose path would not reach the program as it is.
pub(crate) fn from_checkout(
    servers: &[ToolServer],
    checkout: &Path,
) -> Result<Vec<ToolServer>, NoPath> {
    let servers = servers.iter().map(|server| {
        let is = match &server.is {
            ServerIs::Program(program) if is_relative_path(program.command()) => {
                let refused = |why| NoPath {
                    server: server.name.clone(),
                    why,
                };
                let whole = whole_path(program.command(), checkout)
                    .ok_or_else(|| refused(ToolsFault::Character))?;
                let program = ServerProgram::parse(whole, program.arguments().to_vec());
                ServerIs::Program(program.map_err(|row| refused(row.why))?)
            }
            ServerIs::Program(_) | ServerIs::Address(_) => server.is.clone(),
        };
        let name = server.name.clone();
        Ok(ToolServer { name, is })
    });
    servers.collect()
}

/// Whether `command` is a path that begins where the program is started. One without a slash is looked
/// for on the path of the environment.
fn is_relative_path(command: &str) -> bool {
    command.contains('/') && !command.starts_with('/')
}

/// The path `command` from the `checkout`; `None` when it is no text.
fn whole_path(command: &str, checkout: &Path) -> Option<String> {
    let whole: PathBuf = checkout.join(command).components().collect();
    whole.into_os_string().into_string().ok()
}

#[cfg(test)]
#[path = "tool_servers_tests.rs"]
mod tests;
