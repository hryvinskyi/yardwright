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
use yw_domain::handle::Handle;
use yw_domain::project::ProjectSlug;

use super::open;
use super::secret_input::{StandardInput, TokenInput as _};
use crate::cli::{OpenArgs, TryArgs};
use crate::context::Context;
use crate::failure::{Failure, sentence};
use crate::git::Git;
use engine::Engine;
use place::Place;
use record::{Record, Records};
use steps::{Cleared, Steps, clear};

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
        let governed = self.ctx.checkout()?.map(|checkout| CredentialKey {
            server: checkout.config().server.clone(),
            project: checkout.config().project.clone(),
        });
        match (self.record(governed.as_ref())?, governed) {
            (Some(record), Some(key)) if record.key != key => Err(set_up_already(
                &key,
                " The try that was made here earlier is still there; yw try --remove takes it away.",
            )),
            (Some(record), _) if record.is_whole => self.start_again(&record).await,
            (Some(record), _) => {
                self.ctx.printer.note(
                    "A try that did not get to its end left something here; taking that away first.",
                );
                let engine = engine_of(&record).await?;
                let cleared = self.clear(&record, engine.as_ref()).await;
                if !cleared.left.is_empty() {
                    return Err(left_behind(&cleared));
                }
                self.begin().await
            }
            (None, Some(key)) => Err(set_up_already(&key, "")),
            (None, None) => self.begin().await,
        }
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
        self.agree(&plan(&record, &engine, &self.place, ctx)?)?;
        let made = self.steps(&engine).make(&mut record, &shown).await;
        if let Err(failure) = made {
            let cleared = self.clear(&record, Some(&engine)).await;
            return Err(failure.followed_by(&after_failure(&cleared)));
        }
        self.show_running(&record, "yw runs on this computer");
        self.open_board().await;
        Ok(())
    }

    async fn start_again(&self, record: &Record) -> Result<(), Failure> {
        let engine = Engine::again(&record.used).await?;
        self.steps(&engine).start_again(record).await?;
        let has_settings = self.place.settings().map_err(unreadable)?.is_some();
        if !has_settings {
            self.place
                .write_settings(&record.settings)
                .map_err(unreadable)?;
        }
        self.steps(&engine).keep(record)?;
        self.show_running(record, "yw runs again, with what it held");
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
        let record = self.known()?;
        self.agree(&format!(
            "This removes the yw server of {} and everything in it for good: the project {}, its items and its messages. There is no way back.",
            self.place.root().display(),
            record.key.project
        ))?;
        let engine = engine_of(&record).await?;
        let cleared = self.clear(&record, engine.as_ref()).await;
        if !cleared.left.is_empty() {
            return Err(left_behind(&cleared));
        }
        let answer = Answer::of(&record, State::Removed);
        self.ctx
            .printer
            .show(&answer, || "The try is removed.".to_owned());
        if cleared.keeps_settings {
            let file = self.place.settings_file();
            self.ctx.printer.warn(&format!(
                "{} is not as yw try wrote it, so it stays, and it leads to a server that is no longer there; delete it before the next yw try.",
                file.display()
            ));
        }
        if engine.is_none() {
            self.ctx.printer.warn(
                "The container program of this try is no longer here; what it kept of the server was not removed.",
            );
        }
        Ok(())
    }

    /// The try that `--stop` or `--remove` is about.
    fn known(&self) -> Result<Record, Failure> {
        let governed = self.ctx.checkout().ok().flatten();
        let key = governed.map(|checkout| CredentialKey {
            server: checkout.config().server.clone(),
            project: checkout.config().project.clone(),
        });
        self.record(key.as_ref())?
            .ok_or_else(|| Failure::refused("no_try", "No try of yw was made in this repository."))
    }

    /// Shows what will be done, and goes on only when the person agrees.
    fn agree(&self, what: &str) -> Result<(), Failure> {
        eprintln!("{what}");
        if self.is_agreed {
            return Ok(());
        }
        let mut input = StandardInput::new(&|name| self.ctx.var(name));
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

fn left_behind(cleared: &Cleared) -> Failure {
    Failure::refused("left_behind", left(cleared))
}

fn left(cleared: &Cleared) -> String {
    format!(
        "This could not be taken away: {}. Run yw try --remove to try again.",
        cleared.left.join("; ")
    )
}

fn unreadable(error: std::io::Error) -> Failure {
    Failure::config(
        "unreadable_settings",
        sentence(&format!("the settings file of this repository: {error}")),
    )
}
