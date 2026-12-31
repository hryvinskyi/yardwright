//! `yw try`: a yw server of a person's own on this computer, with the repository they stand in as its
//! project. Stopped it keeps its data, and removed it leaves nothing.

mod address;
mod engine;
mod names;
mod place;
mod record;
mod steps;

use std::path::Path;

use serde::Serialize;

use yw_client::credentials::{CredentialKey, TOKEN_VAR};
use yw_client::server_url::ServerUrl;
use yw_client::state::{AllLocks, StateDir};
use yw_domain::handle::Handle;
use yw_domain::project::ProjectSlug;

use super::at_rest::at_rest;
use super::consent::agreed;
use super::open;
use crate::cli::{OpenArgs, TryArgs};
use crate::context::Context;
use crate::failure::Failure;
use crate::git::Git;
use engine::Engine;
use place::Place;
#[cfg(unix)]
pub(super) use place::Place as WorkTree;
use record::{Record, Records};
use steps::{Cleared, Steps, clear, keep};

/// What there is of the try after the command.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Running,
    Stopped,
    Removed,
}

#[derive(Serialize)]
struct Answer<'a> {
    state: State,
    server: &'a ServerUrl,
    project: &'a ProjectSlug,
    member: &'a Handle,
    folder: &'a Path,
    /// The name of the container and of the volume with the data.
    container: &'a str,
}

impl<'a> Answer<'a> {
    fn of(record: &'a Record, state: State) -> Self {
        Self {
            state,
            server: &record.key.server,
            project: &record.key.project,
            member: &record.admin,
            folder: &record.root,
            container: &record.name,
        }
    }
}

/// Starts a server on this computer for the repository around the current directory, or the one that was
/// started there earlier; stops it, or removes it, where the arguments say so.
///
/// # Errors
/// A [`Failure`], before which everything made until then was taken away again, or was named.
pub async fn try_out(args: TryArgs, ctx: &Context) -> Result<(), Failure> {
    let place = Place::around(&ctx.cwd).ok_or_else(|| {
        Failure::config(
            "not_a_repository",
            "yw try sets yw up for a git repository, and there is none here; run it inside one.",
        )
    })?;
    let records = Records::new(ctx.locations()?.state_dir());
    let here = Here {
        place,
        records,
        ctx,
        is_agreed: args.yes,
    };
    if args.stop {
        here.stop().await
    } else if args.remove {
        here.remove().await
    } else {
        here.start().await
    }
}

/// The repository the command runs in, and what the command works with there.
struct Here<'a> {
    place: Place,
    records: Records,
    ctx: &'a Context,
    /// Whether the person agreed on the command line already.
    is_agreed: bool,
}

impl Here<'_> {
    async fn start(&self) -> Result<(), Failure> {
        if self
            .ctx
            .var(TOKEN_VAR)
            .is_some_and(|value| !value.is_empty())
        {
            return Err(Failure::config(
                "token_in_environment",
                format!(
                    "{TOKEN_VAR} is set, and every command would sign in with it rather than as the admin of the try; unset it and run yw try again."
                ),
            ));
        }
        let governed = self.governed()?;
        match (self.record(governed.as_ref())?, governed) {
            (Some(record), Some(key)) if record.key != key => Err(set_up_already(
                &key,
                " The try that was made here earlier is still there; yw try --remove takes it away.",
            )),
            (Some(record), _) if record.is_whole => self.start_again(record).await,
            (Some(mut record), _) => {
                self.ctx.printer.note(
                    "A try that was not made to its end, or not taken away to its end, left something here; taking that away first.",
                );
                let cleared = self.take_away(&mut record).await?;
                if cleared.keeps_settings {
                    let stays = self.settings_stay(&record);
                    return Err(Failure::refused("set_up_already", stays));
                }
                self.begin().await
            }
            (None, Some(key)) => Err(set_up_already(&key, "")),
            (None, None) => self.begin().await,
        }
    }

    /// The server and the project that the settings file here leads to.
    fn governed(&self) -> Result<Option<CredentialKey>, Failure> {
        let checkout = self.ctx.checkout()?;
        Ok(checkout.map(|checkout| CredentialKey {
            server: checkout.config().server.clone(),
            project: checkout.config().project.clone(),
        }))
    }

    /// The try of this repository: the one made here, or the one whose settings file moved here with its
    /// folder.
    ///
    /// # Errors
    /// `try_elsewhere` when the settings file is a copy of that of a try in another folder.
    fn record(&self, governed: Option<&CredentialKey>) -> Result<Option<Record>, Failure> {
        let root = self.place.root();
        if let Some(record) = self.records.made_in(root) {
            return Ok(Some(record));
        }
        let Some(mut record) = governed.and_then(|key| self.records.of_server(key)) else {
            return Ok(None);
        };
        let first = Place::around(&record.root);
        if first.is_some_and(|place| matches!(place.settings(), Ok(Some(_)))) {
            let folder = record.root.display();
            return Err(Failure::refused(
                "try_elsewhere",
                format!(
                    "The yw server here is that of the try in {folder}; run the command there."
                ),
            ));
        }
        record.root = root.to_owned();
        Ok(Some(record))
    }

    async fn begin(&self) -> Result<(), Failure> {
        let ctx = self.ctx;
        let engine = Engine::find(&|name| ctx.var(name)).await?;
        let root = self.place.root();
        let folder = root.file_name().unwrap_or_default().to_string_lossy();
        let user = ["USER", "USERNAME", "LOGNAME"]
            .into_iter()
            .find_map(|name| ctx.var(name))
            .unwrap_or_default();
        let (Some(project), Some(admin)) = (names::project(&folder), names::admin(&user)) else {
            return Err(Failure::config(
                "no_name",
                "yw could make no name for the project of this folder.",
            ));
        };
        let shown = names::shown(Git::new(root).person().as_deref(), &admin);
        let mut record = Record::new(root, &engine, project, admin)?;
        let plan = plan(&record, &engine, &self.place, ctx)?;
        agreed(&plan, self.is_agreed, ctx)?;
        let made = self.steps(&engine).make(&mut record, &shown).await;
        if let Err(failure) = made {
            let cleared = self.clear(&record, Some(&engine)).await;
            return Err(failure.followed_by(&after_failure(&cleared)));
        }
        self.show_running(&record, "yw runs on this computer");
        self.open_board().await;
        Ok(())
    }

    async fn start_again(&self, mut record: Record) -> Result<(), Failure> {
        let engine = Engine::again(&record.used).await?;
        self.steps(&engine).start_again(&mut record).await?;
        self.show_running(&record, "yw runs again, with what it held");
        self.open_board().await;
        Ok(())
    }

    async fn stop(&self) -> Result<(), Failure> {
        let record = self.known()?;
        let engine = Engine::again(&record.used).await?;
        if let Some(container) = engine.container(record.tag()).await? {
            container.stop().await?;
        }
        let answer = Answer::of(&record, State::Stopped);
        self.ctx.printer.show(&answer, || {
            "The server of this try is stopped and keeps its data; yw try starts it again."
                .to_owned()
        });
        Ok(())
    }

    async fn remove(&self) -> Result<(), Failure> {
        let mut record = self.known()?;
        drop(self.nobody_works(&record)?);
        let question = format!(
            "This removes the yw server of {} and everything in it for good: the project {}, its items, its messages and what yw noted of its runs. There is no way back. The branches and worktrees of the runs stay.",
            self.place.root().display(),
            record.key.project
        );
        agreed(&question, self.is_agreed, self.ctx)?;
        let cleared = self.take_away(&mut record).await?;
        let answer = Answer::of(&record, State::Removed);
        self.ctx
            .printer
            .show(&answer, || "The try is removed.".to_owned());
        if cleared.keeps_settings {
            self.ctx.printer.warn(&self.settings_stay(&record));
        }
        Ok(())
    }

    /// Makes sure that nobody works with the try, and that nobody begins to while the answer lives.
    fn nobody_works(&self, record: &Record) -> Result<AllLocks, Failure> {
        let state = StateDir::new(self.ctx.locations()?.state_dir(), &record.key);
        at_rest(&state, self.ctx)
    }

    /// Takes away what is there of the try, and says so where its container program is gone.
    ///
    /// # Errors
    /// With the try as it was: `state_in_use` while somebody works with it, and the [`Failure`] of a
    /// container program that does not answer. `left_behind`, which names what stays.
    async fn take_away(&self, record: &mut Record) -> Result<Cleared, Failure> {
        let engine = engine_of(record).await?;
        let nobody_works = self.nobody_works(record)?;
        // From here on the next try takes away what this leaves, and does not start it again.
        record.is_whole = false;
        keep(record, &self.records)?;
        let cleared = self.clear(record, engine.as_ref()).await;
        drop(nobody_works);
        if engine.is_none() {
            self.ctx.printer.warn(&format!(
                "The container program of this try is no longer here; what it kept of the server, under the name {}, was not removed.",
                record.name
            ));
        }
        if cleared.left.is_empty() {
            Ok(cleared)
        } else {
            Err(Failure::refused("left_behind", left(&cleared)))
        }
    }

    /// What there is to know of a settings file that was changed since the try, which is gone, wrote it.
    fn settings_stay(&self, record: &Record) -> String {
        let file = self.place.settings_file();
        let file = file.display();
        let leads_to = self.governed().ok().flatten();
        if leads_to.is_some_and(|key| key.server == record.key.server) {
            format!(
                "{file} is not as yw try wrote it, so it stays. It leads to a server that is no longer there, and git lists it again: delete it before the next yw try."
            )
        } else {
            format!("{file} is another file than the one yw try wrote, so it stays as it is.")
        }
    }

    /// The try that `--stop` or `--remove` is about.
    fn known(&self) -> Result<Record, Failure> {
        let governed = self.governed().ok().flatten();
        self.record(governed.as_ref())?
            .ok_or_else(|| Failure::refused("no_try", "No try of yw was made in this repository."))
    }

    fn steps<'a>(&'a self, engine: &'a Engine) -> Steps<'a> {
        Steps {
            engine,
            place: &self.place,
            records: &self.records,
            ctx: self.ctx,
        }
    }

    async fn clear(&self, record: &Record, engine: Option<&Engine>) -> Cleared {
        clear(record, engine, &self.place, &self.records, self.ctx).await
    }

    fn show_running(&self, record: &Record, what: &str) {
        let Record { key, admin, .. } = record;
        let CredentialKey { server, project } = key;
        self.ctx.printer.show(&Answer::of(record, State::Running), || {
            let mut text = format!(
                "{what}: {server}, project {project}, signed in as {admin}.\n\n  yw open            the board in your browser\n  yw new \"…\"         a first work item\n  yw try --stop      stop the server; yw try starts it again\n  yw try --remove    remove it with everything in it\n"
            );
            if cfg!(windows) {
                text.push_str("\nyw run, which has an agent work on an item by itself, does not work on Windows.\n");
            }
            text
        });
    }

    /// Opens the board, unless a program reads the answer.
    async fn open_board(&self) {
        if self.ctx.printer.is_json() {
            return;
        }
        let board = OpenArgs {
            key: None,
            print: false,
        };
        if let Err(failure) = open::open(board, self.ctx).await {
            self.ctx.printer.warn(&failure.message);
        }
    }
}

/// What will be made, for the person who is to agree.
fn plan(record: &Record, engine: &Engine, place: &Place, ctx: &Context) -> Result<String, Failure> {
    let CredentialKey { server, project } = &record.key;
    let mut plan = format!(
        "yw try starts a yw server on this computer, for you alone, with this repository as its project:\n\n  \
         folder    {folder}\n  \
         project   {project}\n  \
         you       {admin}, its admin\n  \
         server    {server}, in a container of {program}, reached from this computer alone\n  \
         image     {image}, downloaded unless it is here\n  \
         files     {file}, which git will not list, and a sign-in in {sign_in}\n\n\
         A browser keeps one sign-in for all yw servers at 127.0.0.1: signing in to this one ends that of another, and the other way round.\n\n\
         yw try --remove takes all of it but the image away again.",
        folder = place.root().display(),
        admin = record.admin,
        program = engine.title(),
        image = record.image,
        file = place.settings_file().display(),
        sign_in = ctx.locations()?.credentials_file().display(),
    );
    if engine.is_emulating() {
        plan.push_str("\nThe image is built for another processor than this computer's, so the server runs in emulation, more slowly.");
    }
    Ok(plan)
}

/// The container program of a try that is to be taken away; none when it is no longer installed.
async fn engine_of(record: &Record) -> Result<Option<Engine>, Failure> {
    match Engine::again(&record.used).await {
        Ok(engine) => Ok(Some(engine)),
        Err(failure) if failure.code == engine::GONE => Ok(None),
        Err(failure) => Err(failure),
    }
}

fn set_up_already(key: &CredentialKey, more: &str) -> Failure {
    let CredentialKey { server, project } = key;
    Failure::refused(
        "set_up_already",
        format!(
            "This repository works with the project {project} on {server} already, so nothing was made; yw open shows its board.{more}"
        ),
    )
}

fn after_failure(cleared: &Cleared) -> String {
    if cleared.left.is_empty() {
        "What had been made until then was taken away again.".to_owned()
    } else {
        left(cleared)
    }
}

fn left(cleared: &Cleared) -> String {
    format!(
        "This could not be taken away: {}. Run yw try --remove to try again.",
        cleared.left.join("; ")
    )
}
