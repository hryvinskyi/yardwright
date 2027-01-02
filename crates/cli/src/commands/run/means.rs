//! What a run of a checkout works with: its settings, where its work goes, the pipeline it follows and
//! the programs of its agents. All of it that is known before the item is, is checked
//! before anything is asked of the server.

use std::path::{Path, PathBuf};

use yw_client::api::{Item, ItemDetail};
use yw_client::git_dirs::GitDirs;
use yw_domain::radar::BranchName;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::copied::CopiedPaths;
use yw_domain::run::pipeline::PipelineName;
use yw_domain::run::start_point::OpensAs;
use yw_run::Pipeline;
use yw_run_local::{GhForge, NotBeside, PipelineChoice, Pipelines, RunSettings, TreeError, Trees};

use super::super::agents::begins_by;
use super::super::pipelines::{Descriptions, fits_settings};
use super::super::reconcile::named_issue;
use super::super::settings::{chosen, own_template, pipelines, require_pool, usable_file};
use super::crew::RunPrograms;
use super::destination::{GH, Goes};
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

    /// Proves that a run can begin from the base of the settings here.
    ///
    /// # Errors
    /// The refusal that names the base, and how to name another.
    pub(super) fn have_a_base(&self) -> Result<(), Failure> {
        let trees = Trees::new(&self.checkout, &runs_root(&self.checkout));
        let Some(why) = lacks_its_base(&trees, &self.settings)? else {
            return Ok(());
        };
        let why = format!(
            "No run was started: {why} Name one that it has: add --base <BRANCH> to the command, or set base under [run] in the run settings."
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

/// Why no run begins from the base of these `settings` in the checkout of the `trees`; none where that is a
/// branch of it, and where it can be one of a remote, which can have got it since it was last asked. Whatever else
/// git finds a commit by, such as HEAD, does not tell its person whose work the run would begin from.
///
/// # Errors
/// A [`Failure`] when git cannot tell what the checkout has.
pub(in crate::commands::run) fn lacks_its_base(
    trees: &Trees,
    settings: &RunSettings,
) -> Result<Option<String>, Failure> {
    let base = &settings.base;
    let remotes = trees.remotes().map_err(not_beside)?;
    let (remote, name) = remotes.split(base);
    let can_be_there = match BranchName::parse_base(name) {
        Ok(name) => remote.is_some() || trees.has_branch(&name).map_err(not_beside)?,
        Err(_) => false,
    };
    Ok((!can_be_there).then(|| {
        format!(
            "the run settings name {base} as the base, and git takes that for no branch of this checkout or of one of its remotes."
        )
    }))
}

/// Whose branch the base of the settings is.
pub(in crate::commands::run) enum BaseIsOf {
    Checkout,
    /// Of a remote, which can have deleted it since the checkout fetched it.
    Remote {
        was_fetched: bool,
    },
}

/// Whose branch the base of these `settings` is, when [`lacks_its_base`] has nothing against it.
///
/// # Errors
/// A [`Failure`] when git cannot tell what the checkout has.
pub(in crate::commands::run) fn base_is_of(
    trees: &Trees,
    settings: &RunSettings,
) -> Result<BaseIsOf, Failure> {
    let remotes = trees.remotes().map_err(not_beside)?;
    if remotes.split(&settings.base).0.is_none() {
        return Ok(BaseIsOf::Checkout);
    }
    let was_fetched = trees.has_fetched(&settings.base).map_err(not_beside)?;
    Ok(BaseIsOf::Remote { was_fetched })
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
        let pipeline = descriptions.begun_with(name)?;
        fits_settings(&pipeline, settings)?;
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
