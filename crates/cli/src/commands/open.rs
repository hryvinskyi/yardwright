//! `yw open`: the board in the person's browser, signed in as whoever the token here signs in as.
//!
//! The link that signs the browser in works once and for a minute, but until then for anybody. So it goes
//! to the browser, or to a person who reads a terminal, and nowhere else: an agent's log and a pipe keep
//! what they are given.

mod browser;

use serde::Serialize;

use yw_client::ClientError;
use yw_domain::handle::Handle;
use yw_domain::project::ProjectSlug;

use crate::cli::OpenArgs;
use crate::context::Context;
use crate::failure::Failure;
use browser::{Browser, SystemBrowser};

/// The board.
const BOARD: &str = "/ui/kanban";

/// What the command did.
#[derive(Serialize)]
struct Shown {
    member: Handle,
    project: ProjectSlug,
    /// The page's path on the server.
    page: String,
    /// The link, where it was printed rather than opened.
    #[serde(skip_serializing_if = "Option::is_none")]
    link: Option<String>,
}

/// Opens the board, or the window of the item the arguments name, in the person's browser. At a terminal
/// it prints the link where no browser opens, or where `--print` asks for that.
///
/// # Errors
/// `not_a_terminal` and `no_browser` where the link would reach nobody but a program; the [`Failure`] of
/// a call, with the address of the sign-in page from a server that is too old.
pub async fn open(args: OpenArgs, ctx: &Context) -> Result<(), Failure> {
    let read = |name: &str| ctx.var(name);
    open_with(args, ctx, &SystemBrowser::new(&read)).await
}

async fn open_with(args: OpenArgs, ctx: &Context, browser: &impl Browser) -> Result<(), Failure> {
    let is_read = ctx.printer.is_at_terminal();
    if args.print && !is_read {
        return Err(Failure::config(
            "not_a_terminal",
            "yw open --print shows its link at a terminal only, because the link signs in whoever reads it.",
        ));
    }
    let opens = !args.print && browser.is_in_sight();
    if !opens && !is_read {
        return Err(no_browser());
    }
    let connection = ctx.connect().await?;
    let page = match &args.key {
        Some(key) => {
            let item = connection.resolve(key).await?;
            let found = connection.client.item(item).await;
            found.map_err(|error| connection.failed(error))?;
            format!("{BOARD}/items/{item}")
        }
        None => BOARD.to_owned(),
    };
    let ticket = connection.client.sign_in_ticket().await.map_err(|error| {
        if matches!(error, ClientError::ServerTooOld { .. }) {
            let server = &connection.key.server;
            return Failure::unreachable(
                error.code(),
                format!("The yw server at {server} is too old to sign a browser in from here; open {server}/ui/login and paste your token."),
            );
        }
        connection.failed(error)
    })?;
    let link = connection.client.sign_in_link(&ticket, &page);
    let is_opened = opens
        && browser
            .open(&link)
            .inspect_err(|error| tracing::debug!(%error, "no browser opened"))
            .is_ok();
    if !is_opened && !is_read {
        return Err(no_browser());
    }
    let shown = Shown {
        member: connection.me.member.handle.clone(),
        project: connection.key.project.clone(),
        page,
        link: (!is_opened).then_some(link),
    };
    ctx.printer.show(&shown, || {
        let Shown {
            member, project, ..
        } = &shown;
        shown.link.as_ref().map_or_else(
            || format!("Your browser opens the board of {project}. Say there that it may sign you in as {member}; the link works for one minute."),
            |link| format!("Open this link within one minute. It signs in whoever opens it first as {member} of {project}:\n{link}"),
        )
    });
    Ok(())
}

fn no_browser() -> Failure {
    Failure::config(
        "no_browser",
        "No browser opens from here, and yw open shows its link at a terminal only, because the link signs in whoever reads it; run yw open --print at a terminal.",
    )
}
