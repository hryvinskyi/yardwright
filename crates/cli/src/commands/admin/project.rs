//! `yw admin project`.

use rand::RngExt as _;

use yw_client::api::{ChangeLook, KeptProject, Look, NewProject, ProjectClosed};
use yw_client::token::Token;
use yw_domain::handle::Handle;
use yw_domain::project::ProjectSlug;

use crate::cli::{ProjectCommand, ProjectNewArgs, ProjectSetArgs};
use crate::context::{Connection, Context};
use crate::failure::Failure;
use crate::output::moment;

/// Runs a command about the project.
///
/// # Errors
/// The [`Failure`] of the command.
pub(super) async fn run(
    command: ProjectCommand,
    connection: &Connection,
    ctx: &Context,
) -> Result<(), Failure> {
    let slug = &connection.me.project.slug;
    match command {
        ProjectCommand::Set(args) => {
            let look = change_look(args, connection).await?;
            ctx.printer.show(&look, || look_text(slug, &look));
            Ok(())
        }
        ProjectCommand::New(args) => make(args, connection, ctx).await,
        ProjectCommand::Keep => {
            let kept = connection.client.keep_project().await;
            let kept = kept.map_err(|error| connection.failed(error))?;
            ctx.printer.show(&kept, || kept_text(slug, &kept));
            Ok(())
        }
    }
}

/// Changes what the arguments name of how the project looks now, and nothing else of it.
async fn change_look(args: ProjectSetArgs, connection: &Connection) -> Result<Look, Failure> {
    let client = &connection.client;
    let was = client.project_look().await;
    let was = was.map_err(|error| connection.failed(error))?;
    let to = Look {
        name: args.name.map_or_else(|| was.name.clone(), |name| name.0),
        colour: args.colour.unwrap_or(was.colour),
    };
    let changed = client.change_look(&ChangeLook { to, was }).await;
    changed.map_err(|error| connection.failed(error))
}

fn look_text(slug: &ProjectSlug, look: &Look) -> String {
    let colour = look.colour.as_str();
    match &look.name {
        Some(name) => {
            format!("The project {slug} is called \"{name}\", and its colour is {colour}.")
        }
        None => {
            format!("The project {slug} has no name besides its slug, and its colour is {colour}.")
        }
    }
}

/// Makes a project and prints the caller's token for it: after its sentence at a terminal, alone on
/// standard output into a pipe, so that `yw admin project new <slug> | yw login --server <url>` signs in
/// to it.
async fn make(args: ProjectNewArgs, connection: &Connection, ctx: &Context) -> Result<(), Failure> {
    let client = &connection.client;
    let new = NewProject {
        slug: args.slug,
        name: args.name,
        colour: args.colour,
        key: Token::from_random(rand::rng().random()),
    };
    let made = client.make_project(&new).await;
    let made = made.map_err(|error| connection.failed(error))?;
    let sentence = format!(
        "Made the project {} on {} with you as its admin. Your token for it is shown only this once; sign in with it by yw login --server {}",
        made.slug,
        client.server(),
        client.server(),
    );
    ctx.printer
        .show_secret(&made, &sentence, made.token.expose())
        .map_err(|_| {
            Failure::refused(
                "token_not_written",
                format!(
                    "The project {} is made, but your token for it could not be written to standard output, so it is lost; the operator of the server gives you another (yw-server admin token rotate {} {}).",
                    made.slug, made.slug, connection.me.member.handle
                ),
            )
            .after_answer()
        })
}

fn kept_text(slug: &ProjectSlug, kept: &KeptProject) -> String {
    match &kept.closed {
        None => format!("The project {slug} is not to be deleted, and takes changes."),
        Some(ProjectClosed::Moved { to }) => {
            let to = to.as_deref().unwrap_or("another server");
            format!("The project {slug} moved to {to}, and takes no changes here.")
        }
        Some(ProjectClosed::Ends { at, by }) => format!(
            "The project {slug} is still to be deleted: {} asked for it again, and it is erased on {}.",
            by.as_ref()
                .map_or("the operator of the server", Handle::as_str),
            moment(*at)
        ),
    }
}
