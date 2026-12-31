//! `yw init`: what a project proposes for the runs of its checkout. It asks no server.

use std::time::{Duration, Instant};

use yw_client::private_file::Principal;

use super::run::Surveyed;
use crate::cli::InitArgs;
use crate::context::Context;
use crate::failure::Failure;

mod shown;
mod told;

use shown::Shown;

/// How long the names and the files of a project may take.
const LOOKS_FOR: Duration = Duration::from_secs(20);

/// Does what `args` say.
///
/// # Errors
/// A [`Failure`] when the project cannot be looked at.
pub fn init(args: &InitArgs, ctx: &Context) -> Result<(), Failure> {
    let principal = Principal::from_env(&|name| ctx.var(name));
    let surveyed = Surveyed::around(&ctx.cwd, &principal, Instant::now() + LOOKS_FOR)?;
    if let Some(why) = &surveyed.unread {
        let known = "What you answered to yw init before is not known";
        ctx.printer.warn(&format!("{known}: {why}"));
    }
    let offers = surveyed.offers();
    let shown = Shown::of(&surveyed, &offers, ctx.var("PATH").as_deref());
    ctx.printer.show(&shown, || shown.text(args.all));
    Ok(())
}
