//! Whether a person sees what a listener shows. Its code is for nobody else: written to a file or to
//! the log of a service, it would lie where the token does.

use std::io::{self, IsTerminal as _};

use crate::failure::Failure;

/// Where a listener shows what it says.
pub(super) trait Screen {
    /// Whether it is a terminal.
    fn is_terminal(&self) -> bool;
}

/// The process's standard output.
pub(super) struct StandardOutput;

impl Screen for StandardOutput {
    fn is_terminal(&self) -> bool {
        io::stdout().is_terminal()
    }
}

/// Lets a code be shown on `screen`.
///
/// # Errors
/// A [`Failure`] when that is no terminal.
pub(super) fn for_a_person(screen: &impl Screen) -> Result<(), Failure> {
    if screen.is_terminal() {
        return Ok(());
    }
    Err(Failure::config(
        "no_terminal",
        "The code that opens the commands, the worktrees, the project and what agents are given on this machine is shown in a terminal alone, and the output of this command goes elsewhere. Start yw run listen in a terminal, or without --commands-from-browser.",
    ))
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
