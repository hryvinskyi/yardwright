//! Whether a run can start in a checkout at all, before anybody asks for one.

use std::path::PathBuf;

use yw_run_local::{RunFile, RunSettings, Trees};

use super::super::agents::{Proofs, Unusable};
use super::super::pipelines::{Offer, Rows};
use super::super::plugged_in::plugged_in;
use super::super::settings::{
    NONE_YET, main_of, own_template, pipelines, require_pool, usable_file,
};
use super::destination::destination;
use super::layout::runs_root;
use super::means::{checkout_here, lacks_its_base};
use crate::context::Context;
use crate::failure::Failure;

/// A checkout in which a run can start, or can once its member gave it run settings from the browser.
pub(in crate::commands::run) struct Ready {
    /// Its main work tree.
    pub(in crate::commands::run) checkout: PathBuf,
    /// What to know of the runs that cannot start in it, though others can.
    pub(in crate::commands::run) amiss: Vec<String>,
}

/// Makes the checks of a start that need no item: for any pipeline the machine names, whether the
/// settings lead to it or a person has to choose it, and with the agents a run usually has or those
/// of any profile. Where one of those pipelines changes no code, a run needs neither a place for its pull
/// request nor the programs that judge work.
///
/// Where its member may give it run settings from the browser, as it `takes_commands`, a checkout without
/// any is ready to wait for them. The project is looked at in the main work tree, so there has to be one.
///
/// # Errors
/// The [`Failure`] a run by the usual pipeline that names no profile would end with, when none can
/// start here.
pub(in crate::commands::run) fn ready(
    takes_commands: bool,
    ctx: &Context,
) -> Result<Ready, Failure> {
    let (dirs, checkout) = checkout_here(ctx)?;
    let file = match usable_file(&dirs) {
        Err(why) if takes_commands && why.code == NONE_YET => {
            main_of(&dirs).map_err(|why| Failure::config(&why.code, why.message))?;
            return Ok(Ready {
                checkout,
                amiss: Vec::new(),
            });
        }
        file => file?,
    };
    require_pool(&dirs, file.settings.worktree)?;
    let led = pipelines(&dirs, &file)?;
    own_template(&dirs, &file)?;
    let offer = Offer::of(&dirs, led);
    let mut proofs = Proofs::default();
    if let Some(why) = refused(&file, |settings| {
        unusable(&mut proofs, &file, settings, &offer, ctx)
    }) {
        return Err(why.into());
    }
    let mut amiss = Rows::of(&dirs, led).amiss();
    if let Some(why) = refused(&file, |settings| {
        proofs.usable(&file, settings, true, ctx).err()
    }) {
        let why = Failure::from(why).message;
        amiss.push(format!("No run with a review can start here. {why}"));
    }
    let trees = Trees::new(&checkout, &runs_root(&checkout));
    let judges = plugged_in(&file.settings, &checkout, &|name| ctx.var(name));
    let of_work = [destination(&trees, &file.settings).err(), judges.err()];
    for why in of_work.into_iter().flatten() {
        if offer.answering.is_empty() {
            return Err(why);
        }
        amiss.push(format!(
            "No run that changes the code can start here. {}",
            why.message
        ));
    }
    if let Some(why) = lacks_its_base(&trees, &file.settings)? {
        amiss.push(format!(
            "No run can begin from the base of the settings here: {why} Set base under [run] in the run settings."
        ));
    }
    Ok(Ready { checkout, amiss })
}

/// Why nobody the file names is fit by `unfit`, told by those a run usually has; none when they are,
/// or those of a profile.
fn refused(
    file: &RunFile,
    mut unfit: impl FnMut(&RunSettings) -> Option<Unusable>,
) -> Option<Unusable> {
    let usual = unfit(&file.settings)?;
    let mut others = file.profiles().filter_map(|name| file.with(name));
    let nobody = !others.any(|settings| unfit(&settings).is_none());
    nobody.then_some(usual)
}

/// Why no run by any pipeline of the `offer` can work with the agents of `settings`; none when one can.
fn unusable(
    proofs: &mut Proofs,
    file: &RunFile,
    settings: &RunSettings,
    offer: &Offer,
    ctx: &Context,
) -> Option<Unusable> {
    let why = proofs.usable(file, settings, true, ctx).err()?;
    let is_usable = offer.has_unreviewed && proofs.usable(file, settings, false, ctx).is_ok();
    (!is_usable).then_some(why)
}
