//! What a run of a checkout works with: its settings, where its work goes, the pipeline it follows and
//! the programs of its agents. All of it that is known before the item is, is checked
//! before anything is asked of the server.

use std::path::{Path, PathBuf};

use yw_client::api::{Item, ItemDetail};
use yw_client::git_dirs::GitDirs;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::copied::CopiedPaths;
use yw_domain::run::pipeline::PipelineName;
use yw_domain::run::start_point::OpensAs;
use yw_run::Pipeline;
use yw_run_local::{
    GhForge, NotBeside, PipelineChoice, Pipelines, RunFile, RunSettings, TreeError, Trees,
};

use super::super::agents::{Proofs, Unusable, begins_by};
use super::super::pipelines::{Descriptions, Offer, Rows};
use super::super::plugged_in::plugged_in;
use super::super::reconcile::named_issue;
use super::super::settings::{chosen, own_template, pipelines, require_pool, usable_file};
use super::crew::RunPrograms;
use super::destination::{GH, Goes, destination};
use super::layout::runs_root;
use crate::context::Context;
use crate::failure::{Failure, sentence};

/// The checkout around the directory a command runs in, by its git directories and its main work
/// tree.
pub(in crate::commands::run) fn checkout_here(
    ctx: &Context,
) -> Result<(GitDirs, PathBuf), Failure> {
    let dirs = GitDirs::around(&ctx.cwd).ok_or_else(|| {
        Failure::config(
            "no_checkout",
            "Run yw run in a checkout of the repository the item is about.",
        )
    })?;
    let checkout = dirs
        .main_work_tree()
        .unwrap_or_else(|| dirs.work_tree().to_path_buf());
    Ok((dirs, checkout))
}

/// What a run that starts works with.
pub(super) struct Means {
    pub(super) checkout: PathBuf,
    pub(super) settings: RunSettings,
    pub(super) goes: Goes,
}

/// The pipeline of a run, and the programs that its steps need.
pub(super) struct Followed {
    pub(super) pipeline: Pipeline,
    pub(super) programs: RunPrograms<'static>,
}

/// Which pipeline a run follows, as far as that is known without its item.
pub(super) enum Follows {
    /// This one.
    Known(Box<Followed>),
    /// The labels of the item say, by the rows of the file.
    ByLabels {
        pipelines: Pipelines,
        descriptions: Descriptions,
    },
}

impl Means {
    /// What a run started here works with, and which pipeline it follows: from the branch `base` when one
    /// is given, else from the one the settings name, with the agents of `profile` when one is named, and
    /// by `pipeline` when one is.
    pub(super) fn here(
        ctx: &Context,
        base: Option<&BranchName>,
        profile: Option<&ProfileName>,
        pipeline: Option<&PipelineName>,
    ) -> Result<(Self, Follows), Failure> {
        let (dirs, checkout) = checkout_here(ctx)?;
        let file = usable_file(&dirs)?;
        let pipelines = pipelines(&dirs, &file)?.clone();
        let own_template = own_template(&dirs, &file)?;
        let mut settings = chosen(&file, profile)?;
        settings.own_template = own_template;
        require_pool(&dirs, settings.worktree)?;
        // Whether the pipeline of the run has a review is not known yet. Only the value of a header can be
        // missing now, and an agent that reviews is given no tool server that would be sent one.
        begins_by(&file, &settings, false, ctx)?;
        let descriptions = Descriptions::of(&dirs);
        let follows = match pipelines.choice(pipeline) {
            PipelineChoice::Known(name) => {
                let followed = Followed::by(&name, &descriptions, &settings, &checkout, ctx)?;
                Follows::Known(Box::new(followed))
            }
            PipelineChoice::ByLabels => Follows::ByLabels {
                pipelines,
                descriptions,
            },
        };
        let trees = Trees::new(&checkout, &runs_root(&checkout));
        if let Some(base) = base {
            settings.base = beside(&trees, &settings, base)?;
        }
        let goes = Goes::of(&trees, &settings)?;
        let means = Self {
            checkout,
            settings,
            goes,
        };
        let means = match &follows {
            Follows::Known(followed) => means.following(&followed.pipeline)?,
            Follows::ByLabels { .. } => means,
        };
        Ok((means, follows))
    }

    /// The same for a run by this `pipeline`, whose work is published where it does any.
    ///
    /// # Errors
    /// Why nothing can be published from here.
    pub(super) fn following(mut self, pipeline: &Pipeline) -> Result<Self, Failure> {
        if pipeline.has_work() {
            self.goes = self.goes.required()?;
        }
        Ok(self)
    }

    /// Proves that the checkout has the base for a run of `item`, unless it is a branch of a remote, which can
    /// have got it since it was last asked.
    ///
    /// # Errors
    /// The refusal that names the base, and how to name another.
    pub(super) fn have_a_base(&self, item: ItemId) -> Result<(), Failure> {
        let base = &self.settings.base;
        let trees = Trees::new(&self.checkout, &runs_root(&self.checkout));
        if trees.remotes().map_err(not_beside)?.split(base).0.is_some() {
            return Ok(());
        }
        let Err(error) = trees.base_now(base) else {
            return Ok(());
        };
        tracing::debug!(%error, "the base of the run settings could not be read");
        let why = format!(
            "No run was started: the run settings name {base} as the base, and this checkout has no such branch and no remote for it. Name one that it has: yw run {item} --base <BRANCH>. Or set base under [run] in the run settings."
        );
        Err(Failure::config("base_is_no_branch", why))
    }

    /// The same with the branch `base` as the one the run works towards.
    pub(super) fn onto(self, base: &BranchName) -> Result<Self, Failure> {
        let trees = Trees::new(&self.checkout, &runs_root(&self.checkout));
        let base = beside(&trees, &self.settings, base)?;
        self.towards(base)
    }

    /// The same with `base`, as the settings would name it.
    pub(super) fn towards(mut self, base: String) -> Result<Self, Failure> {
        self.settings.base = base;
        let trees = Trees::new(&self.checkout, &runs_root(&self.checkout));
        self.goes = Goes::of(&trees, &self.settings)?;
        Ok(self)
    }

    /// The same without the files that git does not keep, which the code of a fork does not get.
    pub(super) fn copying_nothing(mut self) -> Self {
        self.settings.copy = CopiedPaths::default();
        self
    }

    /// The same with the pull request of the run opened as its person chose for it; `None` leaves that to
    /// the settings.
    pub(super) const fn opening(mut self, opens: Option<OpensAs>) -> Self {
        match opens {
            Some(OpensAs::Draft) => self.settings.pull_request.draft = true,
            Some(OpensAs::Ready) => self.settings.pull_request.draft = false,
            None => {}
        }
        self
    }
}

/// How the settings would name the branch `base` of the remote that they name.
pub(super) fn beside(
    trees: &Trees,
    settings: &RunSettings,
    base: &BranchName,
) -> Result<String, Failure> {
    trees.beside(&settings.base, base).map_err(not_beside)
}

/// How the settings would name the branch `base` as the remote has it, also where they name a branch of
/// the checkout: that of an open pull request can hold more here than it shows.
pub(super) fn beside_as_published(
    trees: &Trees,
    settings: &RunSettings,
    base: &BranchName,
) -> Result<String, Failure> {
    let remote = trees.remote_of(&settings.base).map_err(not_beside)?;
    let published = format!("{remote}/{base}");
    trees.beside(&published, base).map_err(not_beside)
}

/// Why no branch can stand in place of the base of the settings.
pub(super) fn not_beside(error: TreeError) -> Failure {
    let why = sentence(&error.to_string());
    let TreeError::NotBeside(not_beside) = &error else {
        let unreadable = Failure::config("unreadable_remotes", why);
        return unreadable.telling(sentence(&error.diagnostic()));
    };
    let code = match not_beside {
        NotBeside::OtherRemote { .. } => "base_of_another_remote",
        NotBeside::NoBranch(_) => "base_is_no_branch",
    };
    Failure::config(code, why)
}

impl Followed {
    /// The pipeline `name` and the programs for it by `settings` in this `checkout`.
    fn by(
        name: &PipelineName,
        descriptions: &Descriptions,
        settings: &RunSettings,
        checkout: &Path,
        ctx: &Context,
    ) -> Result<Self, Failure> {
        let pipeline = descriptions.named(name)?;
        let programs = RunPrograms::of(&pipeline, settings, checkout, ctx)?;
        Ok(Self { pipeline, programs })
    }
}

impl Follows {
    /// The pipeline of a run of the item of `detail` with these `settings`. Its labels are those it has
    /// in yw and those of its issue; the forge is asked for the latter only where they can still decide.
    ///
    /// # Errors
    /// A [`Failure`] when the labels cannot be read, when no run can follow the pipeline they lead to,
    /// and when a program for it cannot be used.
    pub(super) async fn of(
        self,
        detail: &ItemDetail,
        checkout: &Path,
        settings: &RunSettings,
        ctx: &Context,
    ) -> Result<Followed, Failure> {
        match self {
            Self::Known(followed) => Ok(*followed),
            Self::ByLabels {
                pipelines,
                descriptions,
            } => {
                let mut labels = labels_in_yw(detail);
                let name = if let Some(settled) = pipelines.settled_by(&labels) {
                    settled
                } else {
                    labels.extend(labels_of_issue(&detail.item, checkout).await?);
                    pipelines.by_labels(&labels)
                };
                Followed::by(&name, &descriptions, settings, checkout, ctx)
            }
        }
    }
}

/// The labels the item has in yw.
fn labels_in_yw(detail: &ItemDetail) -> Vec<String> {
    let context = detail.context.iter();
    context
        .flat_map(|context| &context.labels)
        .map(ToString::to_string)
        .collect()
}

/// The labels of the item's issue, read as the person signed in to `gh`; none for an item without
/// one.
async fn labels_of_issue(item: &Item, checkout: &Path) -> Result<Vec<String>, Failure> {
    let Some(reference) = &item.external_ref else {
        return Ok(Vec::new());
    };
    let Some((repo, number)) = named_issue(reference) else {
        return Ok(Vec::new());
    };
    let forge = GhForge::new(Path::new(GH), checkout);
    // It waits for a process.
    let read = tokio::task::spawn_blocking(move || forge.issue_labels(&repo, number)).await;
    let why = match read {
        Ok(Ok(labels)) => return Ok(labels),
        Ok(Err(error)) => error.to_string(),
        Err(error) => {
            tracing::debug!(%error, "reading the labels of an issue was cut short");
            "the reading was cut short".to_owned()
        }
    };
    let id = item.id;
    Err(Failure::refused(
        "issue_labels_unread",
        format!(
            "The run of work item #{id} was not started: the labels of {reference} can choose its pipeline and could not be read: {why}. To start it without asking GitHub, name the pipeline: yw run {id} --pipeline <name>."
        ),
    )
    .telling(format!(
        "The labels of {reference} can choose the pipeline of a run of #{id} and could not be read from GitHub, so the run was not started."
    )))
}

/// A checkout in which a run can start.
pub(in crate::commands::run) struct Ready {
    /// Its main work tree.
    pub(in crate::commands::run) checkout: PathBuf,
    /// What to know of the runs that cannot start in it, though others can.
    pub(in crate::commands::run) amiss: Vec<String>,
}

/// Makes the checks of [`start`] that need no item: for any pipeline the machine names, whether the
/// settings lead to it or a person has to choose it, and with the agents a run usually has or those
/// of any profile.
///
/// # Errors
/// The [`Failure`] a run by the usual pipeline that names no profile would end with, when none can
/// start here.
pub(in crate::commands::run) fn ready(ctx: &Context) -> Result<Ready, Failure> {
    let (dirs, checkout) = checkout_here(ctx)?;
    let file = usable_file(&dirs)?;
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
    let trees = Trees::new(&checkout, &runs_root(&checkout));
    destination(&trees, &file.settings)?;
    let mut amiss = Rows::of(&dirs, led).amiss();
    if let Some(why) = refused(&file, |settings| {
        proofs.usable(&file, settings, true, ctx).err()
    }) {
        let why = Failure::from(why).message;
        amiss.push(format!("No run with a review can start here. {why}"));
    }
    if let Err(why) = plugged_in(&file.settings, &checkout, &|name| ctx.var(name)) {
        if !offer.has_answering {
            return Err(why);
        }
        amiss.push(format!(
            "No run that changes the code can start here. {}",
            why.message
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
