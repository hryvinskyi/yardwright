//! How the runs of a repository work on this machine, read from its files and written to them for the
//! person who asks for it in the browser. A change is made to the text as it stands under a lock that
//! every `yw` of this machine takes for it.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::PathBuf;

use yw_client::git_dirs::GitDirs;
use yw_client::private_file::Principal;
use yw_domain::item::SendingKey;
use yw_domain::run::agents::{AgentProgramName, AgentWord};
use yw_domain::run::pipeline::MachinePipelines;
use yw_domain::run::setup::{
    FieldRefused, OfferedProgram, OwnTemplate, ProgramId, RunSetup, SetBase, SetPullRequest,
    SetupAnswer, SetupClosed, SetupDigest, SetupPlace, SetupRefusal, StandingSetup, WantedSetup,
};
use yw_domain::run::tools::GivenChange;
use yw_run::AgentKind;
use yw_run_local::{
    Catalogue, ChangeRefused, MachineProgram, NotBeside, RunFile, SetupFile, Trees,
};

use super::agents::executable;
use super::pipelines::{Offer, is_link};
use super::settings::{path_of_settings, read_template};
use super::work::runs_root;
use crate::context::Context;
use crate::hosts;

mod at_work;
mod changing;
mod commands;
mod descriptions;
mod first;
mod found_project;
mod made;
#[cfg(test)]
mod models_tests;
mod pool;
mod project;
mod putting;
mod tools;
mod turn;

pub(super) use at_work::{AtWork, OpenRuns, held, is_of};
pub(super) use changing::Told;
pub(in crate::commands) use changing::{COMPARES, price_for};
use changing::{Unchanged, Unwritten, not_written};
pub(in crate::commands) use first::{Place, Surveyed};
use made::Made;
pub(super) use pool::{Beside, Lender, PoolAsk, PoolDone, ServerSays, is_ready, unusable};
pub(in crate::commands) use putting::NotPut;
pub(super) use turn::SettingsTurn;

/// The files that say how the runs of a repository work here, with what this machine can work with.
pub(super) struct Setups {
    dirs: GitDirs,
    settings: PathBuf,
    template: PathBuf,
    trees: Trees,
    programs: Vec<MachineProgram>,
    principal: Principal,
}

/// The files as they were read.
struct Found {
    file: SetupFile,
    catalogue: Catalogue,
    made: Made,
}

/// Why the run settings have no text.
enum Unread {
    /// There is no such file.
    NoFile,
    /// It is there and cannot be read.
    Unusable,
}

impl From<Unread> for SetupClosed {
    fn from(unread: Unread) -> Self {
        match unread {
            Unread::NoFile => Self::NoFile,
            Unread::Unusable => Self::Unusable,
        }
    }
}

impl From<SetupRefusal> for Unchanged<SetupAnswer> {
    fn from(refusal: SetupRefusal) -> Self {
        Self::Told(SetupAnswer::Refused(refusal).into())
    }
}

impl From<FieldRefused> for Unchanged<SetupAnswer> {
    fn from(refused: FieldRefused) -> Self {
        SetupRefusal::Field(refused).into()
    }
}

impl From<SetupClosed> for Unchanged<SetupAnswer> {
    fn from(closed: SetupClosed) -> Self {
        Self::Told(SetupAnswer::Closed(closed).into())
    }
}

impl From<Unread> for Unchanged<SetupAnswer> {
    fn from(unread: Unread) -> Self {
        SetupClosed::from(unread).into()
    }
}

impl From<Unwritten> for Unchanged<SetupAnswer> {
    fn from(unwritten: Unwritten) -> Self {
        match unwritten {
            Unwritten::Linked => SetupRefusal::Linked.into(),
            Unwritten::Failed(why) => Self::NotWritten(why),
        }
    }
}

impl Setups {
    /// Those of the repository around the directory `ctx` works in; `None` where there is none.
    pub(super) fn here(ctx: &Context) -> Option<Self> {
        let dirs = GitDirs::around(&ctx.cwd)?;
        let settings = path_of_settings(&dirs);
        Some(Self {
            template: settings.with_file_name(RunFile::OWN_TEMPLATE),
            settings,
            trees: Trees::new(&ctx.cwd, &runs_root(&ctx.cwd)),
            programs: programs(&|name| ctx.var(name)),
            principal: Principal::from_env(&|name| ctx.var(name)),
            dirs,
        })
    }

    /// The git directories of the repository.
    pub(super) const fn dirs(&self) -> &GitDirs {
        &self.dirs
    }

    /// How runs work here.
    pub(super) fn read(&self, runs: &AtWork) -> SetupAnswer {
        match self.found() {
            Ok(found) => stands(found, runs),
            Err(closed) => SetupAnswer::Closed(closed),
        }
    }

    /// Has them work as is `wanted` by a person who was shown the setup that `seen` tells. A change that
    /// was made under this `key` is not made again. The `runs` are looked for during the turn to change
    /// the files.
    pub(super) fn change(
        &self,
        key: &SendingKey,
        seen: &SetupDigest,
        wanted: &WantedSetup,
        runs: impl FnOnce() -> AtWork,
    ) -> Told<SetupAnswer> {
        self.changed(key, seen, wanted, runs)
            .unwrap_or_else(|unchanged| {
                let not_written = SetupAnswer::Refused(SetupRefusal::NotWritten);
                unchanged.told("How runs work here", not_written)
            })
    }

    fn changed(
        &self,
        key: &SendingKey,
        seen: &SetupDigest,
        wanted: &WantedSetup,
        runs: impl FnOnce() -> AtWork,
    ) -> Result<Told<SetupAnswer>, Unchanged<SetupAnswer>> {
        let _turn = self.turn()?;
        let runs = &runs();
        let found = self.found()?;
        let file = &found.file;
        if found.made.has(key) {
            return Ok(stands(found, runs).into());
        }
        if wanted.pull_request.own_template.is_some() && is_link(&self.template) {
            return Err(SetupRefusal::Linked.into());
        }
        let next = match file.changed(seen, wanted, &found.catalogue) {
            Ok(next) => next,
            Err(ChangeRefused::Changed) => {
                let standing = Box::new(standing(found, runs));
                return Err(SetupRefusal::Changed(standing).into());
            }
            Err(ChangeRefused::Field(refused)) => return Err(refused.into()),
            Err(error @ (ChangeRefused::LineEnds | ChangeRefused::Unsafe)) => {
                return Err(Unchanged::NotWritten(error.to_string()));
            }
        };
        if next == *file {
            return Ok(stands(found, runs).into());
        }
        self.is_free(file, &next)?;
        self.has_base(file, &next)?;
        runs.go_on(file.setup(), next.setup())?;
        let given = GivenChange {
            before: file.gives().clone(),
            after: next.gives().clone(),
        };
        runs.keep_what_they_hold(&given, wanted)?;
        let made = found.made.and(key);
        self.write(file, &next, &made)?;
        let news = format!(
            "How runs work here was changed from the browser: {}. Every run that starts from now on works so, from this terminal too.",
            differences(file, &next).join(", ")
        );
        let found = Found {
            file: next,
            catalogue: found.catalogue,
            made,
        };
        Ok(Told {
            answer: stands(found, runs),
            news: Some(news),
        })
    }

    /// The text of the run settings as it is now.
    fn text(&self) -> Result<String, Unread> {
        fs::read_to_string(&self.settings).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                Unread::NoFile
            } else {
                tracing::debug!(%error, "the run settings could not be read");
                Unread::Unusable
            }
        })
    }

    /// What this machine can work with by the `file`.
    fn catalogue(&self, file: &RunFile) -> Result<Catalogue, Unread> {
        // What the file says of pipelines can be unfit while the rest of it is not.
        let led = file.pipelines().cloned().unwrap_or_default();
        let named = Offer::of(&self.dirs, &led).named;
        let remotes = self.trees.remotes().map_err(|error| {
            tracing::debug!(%error, "the remotes could not be listed");
            Unread::Unusable
        })?;
        Ok(Catalogue {
            programs: self.programs.clone(),
            pipelines: MachinePipelines::new(named).unwrap_or_default(),
            remotes,
        })
    }

    /// The files as they are now.
    fn found(&self) -> Result<Found, SetupClosed> {
        let text = self.text()?;
        let file = RunFile::parse(&text).map_err(|_| SetupClosed::Unusable)?;
        let catalogue = self.catalogue(&file)?;
        let own_template = match read_template(&self.template) {
            Ok(Some(text)) => OwnTemplate::Text(text),
            Ok(None) => OwnTemplate::Absent,
            Err(_) => OwnTemplate::InFile,
        };
        let file = SetupFile::read(text, own_template, &catalogue);
        let file = file.map_err(|_| SetupClosed::Unusable)?;
        Ok(Found {
            file,
            catalogue,
            made: Made::beside(&self.settings),
        })
    }

    /// Whether Git can make branches that begin as those of `after` do.
    fn is_free(&self, before: &SetupFile, after: &SetupFile) -> Result<(), Unchanged<SetupAnswer>> {
        let set = before.setup().branch_prefix.as_ref();
        let wanted = after.setup().branch_prefix.as_ref();
        let Some(prefix) = wanted.filter(|prefix| set != Some(*prefix)) else {
            return Ok(());
        };
        let way = self.trees.in_the_way_of(prefix, after.base());
        let Some(branch) = way.map_err(not_written)? else {
            return Ok(());
        };
        let why = format!(
            "there is a branch {branch}, and Git keeps none that begins with {branch}/ beside it"
        );
        Err(FieldRefused::new(SetupPlace::branch_prefix(), &why).into())
    }

    /// Whether the checkout has the branch that work begins from by `after`. One of a remote is looked for
    /// when a run begins.
    fn has_base(
        &self,
        before: &SetupFile,
        after: &SetupFile,
    ) -> Result<(), Unchanged<SetupAnswer>> {
        let (set, wanted) = (&before.setup().base, &after.setup().base);
        let SetBase::Local(branch) = wanted else {
            return Ok(());
        };
        if set == wanted || self.trees.has_branch(branch).map_err(not_written)? {
            return Ok(());
        }
        let why = NotBeside::NoBranch(branch.clone());
        Err(FieldRefused::new(SetupPlace::base(), &why).into())
    }

    /// Writes what differs, and that it was `made`. The template comes first: settings that name one
    /// before it is there would stop every run in between.
    fn write(
        &self,
        before: &SetupFile,
        after: &SetupFile,
        made: &Made,
    ) -> Result<(), Unchanged<SetupAnswer>> {
        let own = |file: &SetupFile| match &file.setup().pull_request.own_template {
            OwnTemplate::Text(text) => Some(text.clone()),
            OwnTemplate::Absent | OwnTemplate::InFile => None,
        };
        let template = own(after).filter(|text| own(before).as_ref() != Some(text));
        let template = template.map(|text| (self.template.as_path(), format!("{text}\n")));
        let changes = before.text() != after.text();
        let settings = changes.then(|| (self.settings.as_path(), after.text().to_owned()));
        let files = template.into_iter().chain(settings);
        self.put(files.collect(), made).map_err(Unchanged::from)
    }
}

/// The programs a run can work in here, as the run settings name them, and which of them are installed.
fn programs(lookup: &(dyn Fn(&str) -> Option<String> + Sync)) -> Vec<MachineProgram> {
    let path = lookup("PATH").map(OsString::from);
    let machine = |id: &str, program: &dyn AgentKind, is_explicit| {
        Some(MachineProgram {
            offered: offered(id, program, is_explicit)?,
            takes: program.takes(),
            is_installed: executable(path.as_deref(), program.command()),
        })
    };
    let explicit = hosts::opted_in(lookup).then_some(&hosts::EXPLICIT_AGENT_PROGRAMS);
    let explicit = explicit.into_iter().flatten();
    let chosen = hosts::AGENT_PROGRAMS.iter();
    let offered = chosen
        .map(|(id, program)| machine(id, *program, false))
        .chain(explicit.map(|(id, program)| machine(id, *program, true)));
    offered.flatten().collect()
}

fn offered(id: &str, program: &dyn AgentKind, is_explicit: bool) -> Option<OfferedProgram> {
    let efforts = program.efforts().iter();
    Some(OfferedProgram {
        id: ProgramId::parse(id).ok()?,
        name: AgentProgramName::parse(program.name()).ok()?,
        efforts: efforts
            .filter_map(|level| AgentWord::parse(level).ok())
            .collect(),
        models: Vec::new(),
        is_explicit,
    })
}

fn standing(found: Found, runs: &AtWork) -> StandingSetup {
    let Found {
        file,
        catalogue,
        made,
    } = found;
    StandingSetup {
        setup: file.setup().clone(),
        digest: file.digest().clone(),
        programs: file.programs(&catalogue, &runs.reported),
        pipelines: catalogue.pipelines,
        described: runs.described.clone(),
        made: made.into_keys(),
    }
}

fn stands(found: Found, runs: &AtWork) -> SetupAnswer {
    SetupAnswer::Stands(Box::new(standing(found, runs)))
}

/// What differs, by its name and without what it is.
fn differences(before: &SetupFile, after: &SetupFile) -> Vec<&'static str> {
    let has_same_profiles = after.has_profiles_of(before);
    let before = before.setup();
    let RunSetup {
        implementer,
        reviewer,
        profiles: _,
        pipeline,
        base,
        branch_prefix,
        pull_request:
            SetPullRequest {
                describe,
                draft,
                template,
                own_template,
            },
    } = after.setup();
    let look = &before.pull_request;
    let looks = (*describe, *draft, *template) == (look.describe, look.draft, look.template);
    [
        (*implementer == before.implementer, "the implementer"),
        (*reviewer == before.reviewer, "the reviewer"),
        (has_same_profiles, "the profiles"),
        (*pipeline == before.pipeline, "the pipeline"),
        (*base == before.base, "the base branch"),
        (
            *branch_prefix == before.branch_prefix,
            "what branches begin with",
        ),
        (looks, "what pull requests look like"),
        (
            *own_template == look.own_template,
            "your own template of pull requests",
        ),
    ]
    .into_iter()
    .filter_map(|(is_same, name)| (!is_same).then_some(name))
    .collect()
}
