//! Asking the person before a command does what they should know of first.

use super::secret_input::{StandardInput, TokenInput as _};
use crate::context::Context;
use crate::failure::Failure;

/// Shows `what` is about to be done, and goes on only when the person agrees; `is_agreed` says that they
/// did so on the command line already.
///
/// # Errors
/// `not_a_terminal` where nobody can be asked, and `not_agreed`.
pub fn agreed(what: &str, is_agreed: bool, ctx: &Context) -> Result<(), Failure> {
    eprintln!("{what}");
    if is_agreed {
        return Ok(());
    }
    let mut input = StandardInput::new(&|name| ctx.var(name));
    if !input.is_terminal() {
        return Err(Failure::config(
            "not_a_terminal",
            "Nothing was done: nobody can be asked here. Run the command at a terminal, or with --yes to agree.",
        ));
    }
    let line = input.visible_line("Go ahead? [y/N] ").unwrap_or_default();
    match line.trim().to_ascii_lowercase().as_str() {
        "y" | "yes" => Ok(()),
        _ => Err(Failure::refused("not_agreed", "Nothing was done.")),
    }
}
