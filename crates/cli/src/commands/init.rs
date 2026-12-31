//! `yw init`: what a project proposes for the runs of its checkout, and the settings made of it. It asks no
//! server.

use std::collections::BTreeSet;
use std::time::Duration;

use serde::Serialize;
use yw_client::private_file::Principal;
use yw_run::RunKey;
use yw_run_local::{ChoiceRefused, Decided, Offers, usual_base};

use super::consent::agreed;
use super::run::{Place, Surveyed};
use crate::cli::InitArgs;
use crate::context::Context;
use crate::failure::{Failure, sentence};

mod change;
mod chosen;
mod project_file;
mod readers;
mod refused;
mod run_checks;
mod shown;
mod told;

use change::{Change, NewBase};
use chosen::chosen;
use project_file::{ProjectFile, ShownFile};
use refused::{not_decided, not_put};
use run_checks::run_checks;
use shown::Shown;

/// How long the names and the files of a project may take.
const LOOKS_FOR: Duration = Duration::from_secs(20);

/// The answer when something could be written.
#[derive(Serialize)]
struct Made<'a> {
    #[serde(flatten)]
    shown: Shown<'a>,
    /// Nothing where no run settings can be made.
    #[serde(flatten)]
    change: Option<Change<'a>>,
    is_written: bool,
    /// The runs that the change stops.
    in_the_way: Vec<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_file: Option<ShownFile<'a>>,
}

/// Does what `args` say.
///
/// # Errors
/// A [`Failure`] when the project cannot be looked at, when a choice cannot be followed, and when the person
/// does not agree.
pub fn init(args: &InitArgs, ctx: &Context) -> Result<(), Failure> {
    if args.run_checks {
        return run_checks(args.yes, ctx);
    }
    let principal = Principal::from_env(&|name| ctx.var(name));
    let mut readers = Vec::new();
    let surveyed = Surveyed::around(&ctx.cwd, &principal, LOOKS_FOR, |files| {
        let (told, asked) = readers::ask(&args.extension, files, ctx)?;
        readers = asked;
        Ok(told)
    })?;
    let unread = surveyed.unread.as_ref().map(|why| {
        let known = "What you answered to yw init before is not known";
        sentence(&format!("{known}: {why}"))
    });
    let offers = surveyed.offers();
    let shown = Shown::of(&surveyed, &offers, &readers, ctx.var("PATH").as_deref());
    if args.look {
        if let Some(why) = unread {
            ctx.printer.warn(&why);
        }
        let text = || format!("{}\n\nNothing was written.", shown.text(args.all));
        ctx.printer.show_foreign(&shown, text);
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
    let wanted = Wanted::of(args, ctx, &surveyed, &offers, place)?;
    let texts = wanted.texts(&surveyed);
    if !texts.is_empty() {
        agreed(&texts.join("\n\n"), args.yes, ctx)?;
    }
    let in_the_way = wanted.write(args, ctx, &surveyed, &principal)?;
    let made = Made {
        shown,
        change: wanted.change(),
        is_written: wanted.settings().is_some(),
        in_the_way: in_the_way.iter().map(RunKey::as_str).collect(),
        project_file: wanted.project_file.as_ref().map(ProjectFile::shown),
    };
    ctx.printer.show_foreign(&made, || wanted.done(&in_the_way));
    Ok(())
}

/// What a person wants to have written.
struct Wanted<'a> {
    place: &'a Place,
    /// `None` where no run settings can be made.
    decided: Option<Decided>,
    /// Of settings that are new.
    base: Option<NewBase>,
    project_file: Option<ProjectFile>,
}

impl<'a> Wanted<'a> {
    fn of(
        args: &InitArgs,
        ctx: &Context,
        surveyed: &Surveyed,
        offers: &Offers<'_>,
        place: &'a Place,
    ) -> Result<Self, Failure> {
        let project_file = ProjectFile::asked(args, ctx)?;
        let base = if surveyed.file.is_none() {
            Some(base_of(surveyed)?)
        } else {
            None
        };
        let decided = offers.decide(
            &chosen(args, offers)?,
            base.as_ref().and_then(NewBase::named),
        );
        let has_check = !matches!(decided, Err(ChoiceRefused::NoCheck));
        let decided = decided.map_err(|why| not_decided(&why, offers, place));
        let takes_runs = place.takes_runs();
        // What is for everybody does not wait for what this machine runs.
        let can_wait = project_file.is_some() && (!has_check || takes_runs.is_err());
        let decided = match takes_runs.and(decided) {
            Ok(decided) => Some(decided),
            Err(why) if can_wait => {
                ctx.printer.warn(&why.message);
                None
            }
            Err(why) => return Err(why),
        };
        Ok(Self {
            place,
            decided,
            base,
            project_file,
        })
    }

    fn change(&self) -> Option<Change<'_>> {
        let decided = self.decided.as_ref()?;
        Some(Change::of(decided, self.base.as_ref()))
    }

    /// What was decided, when it makes a file other than it is.
    fn settings(&self) -> Option<&Decided> {
        let decided = self.decided.as_ref();
        decided.filter(|one| one.settings.is_some() || one.answers.is_some())
    }

    /// What is about to be written, each file for itself.
    fn texts(&self, surveyed: &Surveyed) -> Vec<String> {
        let settings = self.settings().and_then(|_| self.change());
        let settings = settings.map(|change| change.text(self.place, surveyed));
        let project = self.project_file.as_ref().and_then(ProjectFile::text);
        settings.into_iter().chain(project).collect()
    }

    /// Writes it; the runs in the way of the run settings.
    fn write(
        &self,
        args: &InitArgs,
        ctx: &Context,
        surveyed: &Surveyed,
        principal: &Principal,
    ) -> Result<BTreeSet<RunKey>, Failure> {
        let mut in_the_way = BTreeSet::new();
        if let Some(decided) = self.settings() {
            let locations = ctx.locations()?;
            let state = locations.state_dir();
            in_the_way = surveyed
                .put(self.place, decided, args.despite_runs, state, principal)
                .map_err(|why| not_put(&why, self.place))?;
        }
        if let Some(file) = &self.project_file {
            file.write().map_err(|why| {
                if self.settings().is_none() {
                    return why;
                }
                why.followed_by("What you agreed to for the runs here is written all the same.")
            })?;
        }
        Ok(in_the_way)
    }

    /// What was done.
    fn done(&self, in_the_way: &BTreeSet<RunKey>) -> String {
        let change = self.change();
        let settings = change.map(|change| change.done(self.place, in_the_way));
        let project = self.project_file.as_ref().map(ProjectFile::done);
        let said: Vec<String> = settings.into_iter().chain(project).collect();
        said.join("\n")
    }
}

/// What new settings say of the branch that work begins from.
fn base_of(surveyed: &Surveyed) -> Result<NewBase, Failure> {
    let base = usual_base(&surveyed.top).map_err(|error| {
        let why = format!("The branch that work begins from is not known: {error}");
        Failure::config("no_base", sentence(&why))
    })?;
    Ok(NewBase::of(base))
}
