//! `yw init`: what a project proposes for the runs of its checkout, and the settings made of it. It asks no
//! server.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde::Serialize;
use yw_client::private_file::Principal;
use yw_domain::run::story::plain_line;
use yw_run::RunKey;
use yw_run_local::{Decided, usual_base};

use super::consent::agreed;
use super::run::{Place, Surveyed};
use crate::cli::InitArgs;
use crate::context::Context;
use crate::failure::{Failure, sentence};

mod change;
mod chosen;
mod refused;
mod shown;
mod told;

use change::Change;
use chosen::chosen;
use refused::{not_decided, not_put};
use shown::Shown;

/// How long the names and the files of a project may take.
const LOOKS_FOR: Duration = Duration::from_secs(20);

/// The answer when something could be written.
#[derive(Serialize)]
struct Made<'a> {
    #[serde(flatten)]
    shown: Shown<'a>,
    #[serde(flatten)]
    change: Change<'a>,
    is_written: bool,
    /// The runs that the change stops.
    in_the_way: Vec<&'a str>,
}

/// Does what `args` say.
///
/// # Errors
/// A [`Failure`] when the project cannot be looked at, when a choice cannot be followed, and when the person
/// does not agree.
pub fn init(args: &InitArgs, ctx: &Context) -> Result<(), Failure> {
    let principal = Principal::from_env(&|name| ctx.var(name));
    let surveyed = Surveyed::around(&ctx.cwd, &principal, Instant::now() + LOOKS_FOR)?;
    let unread = surveyed.unread.as_ref().map(|why| {
        let known = "What you answered to yw init before is not known";
        sentence(&format!("{known}: {why}"))
    });
    let offers = surveyed.offers();
    let shown = Shown::of(&surveyed, &offers, ctx.var("PATH").as_deref());
    if args.look {
        if let Some(why) = unread {
            ctx.printer.warn(&why);
        }
        let text = || format!("{}\n\nNothing was written.", shown.text(args.all));
        ctx.printer.show(&shown, text);
        return Ok(());
    }
    ctx.printer.tell(&shown.text(args.all));
    ctx.printer.tell("");
    let place = surveyed.place.as_ref().ok_or_else(|| {
        let why = "The settings of runs belong to a repository, and there is none here. Make one first: git init";
        Failure::config("not_a_repository", why)
    })?;
    if let Some(why) = unread {
        let why = format!("{why} Nothing was written: put the file right, or remove it.");
        return Err(Failure::config("unread_answers", why));
    }
    let base = if surveyed.file.is_none() {
        let base = usual_base(&surveyed.top).map_err(|error| {
            let why = format!("The branch that work begins from is not known: {error}");
            Failure::config("no_base", sentence(&why))
        })?;
        // One that a person would not see as it is written is theirs to write down.
        base.filter(|base| plain_line(base) == *base)
    } else {
        None
    };
    let decided = offers
        .decide(&chosen(args, &offers)?, base.as_deref())
        .map_err(|why| not_decided(&why, &offers, place))?;
    let change = Change::of(&decided, base.as_deref());
    let is_written = decided.settings.is_some() || decided.answers.is_some();
    let in_the_way = if is_written {
        agreed(&change.text(place, &surveyed), args.yes, ctx)?;
        write(&surveyed, place, &decided, args, &principal, ctx)?
    } else {
        BTreeSet::new()
    };
    let said = change.done(place, &in_the_way);
    let made = Made {
        shown,
        change,
        is_written,
        in_the_way: in_the_way.iter().map(RunKey::as_str).collect(),
    };
    ctx.printer.show(&made, || said);
    Ok(())
}

/// Writes what was `decided`; the runs in its way.
fn write(
    surveyed: &Surveyed,
    place: &Place,
    decided: &Decided,
    args: &InitArgs,
    principal: &Principal,
    ctx: &Context,
) -> Result<BTreeSet<RunKey>, Failure> {
    let locations = ctx.locations()?;
    let state = locations.state_dir();
    let put = surveyed.put(place, decided, args.despite_runs, state, principal);
    put.map_err(|why| not_put(&why, place))
}
