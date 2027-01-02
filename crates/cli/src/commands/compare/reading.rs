//! Reading a comparison and all that it names, and proving that its configurations can work here,
//! before anything is spent on it.

use std::collections::{BTreeMap, BTreeSet};
use std::env::consts::{ARCH, OS};
use std::fmt::Display;
use std::fs;
use std::io;
use std::iter;
use std::path::{Path, PathBuf};

use yw_client::git_dirs::GitDirs;
use yw_client::paths::{own_dir, plain};
use yw_comparison::{Name, Plan};
use yw_domain::item::Title;
use yw_run::Pipeline;
use yw_run_local::{
    ComparisonFile, ConfigurationFault, ConfiguredRun, Environment, KnownTask, NotLaid, Programs,
    RepositoryError, RunSettings, Sum, TaskSource, git_version, version_of,
};

use super::inputs::{Inputs, RULES, UNKNOWN};
use super::surroundings::{in_an_attempt, surroundings};
use crate::commands::run::attempt::{programs_here, variable_of};
use crate::commands::run::{Descriptions, fits_settings};
use crate::context::Context;
use crate::failure::{Failure, sentence};

/// The directory of the comparisons, in yw's own directory of the repository's git directory.
const DIRECTORY: &str = "comparisons";

/// How often a program is asked for its version: one that has much else to do can be too slow once.
const ASKED: usize = 3;

/// A comparison that can be made here.
pub(super) struct Prepared {
    /// Its file.
    pub(super) file: PathBuf,
    /// The checkout whose repository holds its tasks.
    pub(super) checkout: PathBuf,
    /// What it is about.
    pub(super) title: Title,
    /// What is done, how often and for how much.
    pub(super) plan: Plan,
    /// The settings that all configurations share, as the judge works by them.
    pub(super) shared: RunSettings,
    /// The configurations, in the order of the plan.
    pub(super) ways: Vec<Way>,
    /// The tasks, in the order of the plan.
    pub(super) tasks: Vec<Task>,
    /// The repository of the tasks.
    pub(super) source: TaskSource,
    texts: Texts,
    ctx: Context,
}

/// A configuration that can work here.
pub(super) struct Way {
    /// It, as the file says it.
    pub(super) configured: ConfiguredRun,
    /// How its attempts work.
    pub(super) settings: RunSettings,
    /// What is done in them, and in which order.
    pub(super) pipeline: Pipeline,
    /// Those of its programs that do not tell what their work costs.
    pub(super) unpriced: BTreeSet<&'static str>,
    programs: Programs<'static>,
}

/// A task with its text.
pub(super) struct Task {
    /// It, as the file says it.
    pub(super) known: KnownTask,
    /// What its work item says.
    pub(super) text: String,
}

/// The sums of the texts that were read once and stay as they were read.
struct Texts {
    file: Sum,
    shared: Sum,
}

impl Way {
    /// What it is called.
    pub(super) const fn name(&self) -> &Name {
        &self.configured.name
    }

    /// The names of the variables that its agents and commands are given.
    pub(super) fn variables(&self) -> BTreeSet<String> {
        let settings = &self.settings;
        let profiles = [&settings.implementer_profile, &settings.reviewer_profile];
        let given = profiles.into_iter().flat_map(|one| &one.environment);
        let own = settings.variables.iter().cloned();
        own.chain(given.map(ToString::to_string)).collect()
    }
}

impl Prepared {
    /// The comparison in `file`, whose tasks are of the checkout that `ctx` is in. What is tried
    /// out keeps its state in `folder`.
    ///
    /// # Errors
    /// A [`Failure`] with the first thing that keeps it from being made here.
    pub(super) fn read(file: PathBuf, folder: &Path, ctx: &Context) -> Result<Self, Failure> {
        let dirs = checkout_around(ctx)?;
        let checkout = dirs.work_tree().to_owned();
        let own_folder = file.parent().unwrap_or(&file);
        let text = text_of(&file)?;
        let unfit = |error: &dyn Display| {
            let message = format!("{} is not valid: {error}", file.display());
            Failure::config("invalid_comparison", sentence(&message))
        };
        let parsed = ComparisonFile::parse(&text, own_folder).map_err(|error| unfit(&error))?;
        let shared = text_of(parsed.settings())?;
        let texts = Texts {
            file: Sum::of([&text]),
            shared: Sum::of([&shared]),
        };
        let compared = parsed.over(&shared).map_err(|error| unfit(&error))?;
        let ctx = surroundings(ctx, &checkout, folder)?;
        let descriptions = Descriptions::of(&dirs);
        let ways = compared.configurations.into_iter().map(|configured| {
            let name = configured.name.clone();
            Way::of(configured, &descriptions, &ctx).map_err(|mut failure| {
                failure.message = format!("The configuration {name}: {}", failure.message);
                failure
            })
        });
        let ways = ways.collect::<Result<_, _>>()?;
        let tasks = compared.tasks.into_iter().map(|known| {
            let text = text_of(&known.text)?;
            Ok(Task { known, text })
        });
        Ok(Self {
            title: compared.title,
            plan: compared.plan,
            shared: in_an_attempt(&compared.shared),
            ways,
            tasks: tasks.collect::<Result<_, Failure>>()?,
            source: TaskSource::of(&checkout).map_err(|error| no_repository(&error))?,
            file,
            checkout,
            texts,
            ctx,
        })
    }

    /// What it is made from, as that is now.
    ///
    /// # Errors
    /// A [`Failure`] when a file of it cannot be read, or git does not work.
    pub(super) fn inputs(&self) -> Result<Inputs, Failure> {
        let unlaid =
            |error: NotLaid| Failure::config("invalid_comparison", sentence(&error.to_string()));
        let mut tasks = BTreeMap::new();
        for task in &self.tasks {
            tasks.insert(task.known.name.clone(), task.known.sum().map_err(unlaid)?);
        }
        let mut configurations = BTreeMap::new();
        let mut programs = BTreeMap::new();
        for way in &self.ways {
            let sum = way.configured.sum(&way.pipeline).map_err(unlaid)?;
            configurations.insert(way.name().clone(), sum);
            way.versions(&mut programs, &self.ctx);
        }
        let in_the_set = self.tasks.iter().flat_map(|task| {
            let sum = tasks.get(&task.known.name).map(Sum::as_str);
            [task.known.name.as_str(), sum.unwrap_or_default()]
        });
        let set = Sum::of(in_the_set);
        let git = git_version().map_err(|error| {
            Failure::config("git_failed", format!("Git could not be started: {error}."))
        })?;
        Ok(Inputs {
            file: self.texts.file.clone(),
            shared: self.texts.shared.clone(),
            set,
            tasks,
            configurations,
            rules: RULES,
            yw: env!("CARGO_PKG_VERSION").to_owned(),
            git,
            system: format!("{OS} {ARCH}"),
            programs,
        })
    }

    /// The configuration called `name`.
    pub(super) fn way(&self, name: &Name) -> Option<&Way> {
        self.ways.iter().find(|way| way.name() == name)
    }

    /// The task called `name`, with its place among the tasks, from 1.
    pub(super) fn task(&self, name: &Name) -> Option<(u64, &Task)> {
        (1..)
            .zip(&self.tasks)
            .find(|(_, task)| task.known.name == *name)
    }
}

impl Way {
    /// `configured`, when its attempts can be made in the directory and by the environment of
    /// `ctx`.
    fn of(
        configured: ConfiguredRun,
        descriptions: &Descriptions,
        ctx: &Context,
    ) -> Result<Self, Failure> {
        let unfit = |error: ConfigurationFault| {
            Failure::config("invalid_comparison", sentence(&error.to_string()))
        };
        let pipeline = descriptions.named(&configured.pipeline)?;
        configured.follows(&pipeline).map_err(unfit)?;
        let settings = in_an_attempt(&configured.run.settings);
        fits_settings(&pipeline, &settings)?;
        let programs = programs_here(&configured.run, &settings, &pipeline, ctx)?;
        let of_the_roles = [programs.implementer, programs.reviewer];
        let unpriced = configured
            .without_price(of_the_roles.map(|program| program as _))
            .map_err(unfit)?;
        Ok(Self {
            configured,
            settings,
            pipeline,
            unpriced,
            programs,
        })
    }

    /// Asks each of its programs for its version, unless `known` holds it already.
    fn versions(&self, known: &mut BTreeMap<String, String>, ctx: &Context) {
        let own = variable_of(ctx);
        let environment = Environment::new(&own, &self.settings.variables);
        for program in [self.programs.implementer, self.programs.reviewer] {
            known.entry(program.name().to_owned()).or_insert_with(|| {
                let isolation = self.programs.isolations.get(program.command());
                let mut asked = iter::repeat_with(|| version_of(program, isolation, &environment));
                let said = asked.by_ref().take(ASKED).flatten().next();
                said.unwrap_or_else(|| UNKNOWN.to_owned())
            });
        }
    }
}

/// The file that `named` says: the name of a folder where the comparisons of the repository lie, or
/// a path from where the command was given.
///
/// # Errors
/// A [`Failure`] when neither is there.
pub(super) fn file_of(named: &str, ctx: &Context) -> Result<PathBuf, Failure> {
    let dirs = checkout_around(ctx)?;
    let kept = own_dir(&plain(dirs.common_dir())).join(DIRECTORY);
    let by_name =
        Name::parse(named).map(|name| kept.join(name.as_str()).join(ComparisonFile::NAME));
    let by_path = ctx.cwd.join(named);
    let by_path = if by_path.is_dir() {
        by_path.join(ComparisonFile::NAME)
    } else {
        by_path
    };
    let places = by_name.into_iter().chain([by_path]);
    let found = places.into_iter().find(|place| place.is_file());
    let file = found.ok_or_else(|| {
        let message = format!(
            "There is no comparison {named}: neither {} nor a file at that path.",
            kept.join(named).join(ComparisonFile::NAME).display()
        );
        Failure::config("no_comparison", message)
    })?;
    Ok(file.canonicalize().unwrap_or(file))
}

/// The checkout that `ctx` is in.
///
/// # Errors
/// A [`Failure`] when it is in none.
pub(super) fn checkout_around(ctx: &Context) -> Result<GitDirs, Failure> {
    GitDirs::around(&ctx.cwd)
        .ok_or_else(|| Failure::config("no_checkout", "No git checkout was found."))
}

fn text_of(file: &Path) -> Result<String, Failure> {
    fs::read_to_string(file).map_err(|error: io::Error| {
        let message = format!("{} cannot be read: {error}.", file.display());
        Failure::config("invalid_comparison", message)
    })
}

/// That no repository can be made for an attempt.
pub(super) fn no_repository(error: &RepositoryError) -> Failure {
    Failure::config("comparison_impossible", sentence(&error.to_string()))
}
