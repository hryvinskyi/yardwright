//! What others do to the work items a member follows: `news`, `follow` and `unfollow`.

use yw_client::api::{ItemName, News, NewsEntry};

use crate::cli::{KeyArgs, NewsArgs};
use crate::commands::slot::clock;
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// Follows an item.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn follow(args: KeyArgs, ctx: &Context) -> Result<(), Failure> {
    set_following(args, true, ctx).await
}

/// Ends the caller's follow of an item.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn unfollow(args: KeyArgs, ctx: &Context) -> Result<(), Failure> {
    set_following(args, false, ctx).await
}

async fn set_following(args: KeyArgs, following: bool, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let answer = connection
        .client
        .follow(item, following)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&answer, || {
        if answer.following {
            format!("You follow #{item}: `yw news` tells you what others do to it.")
        } else {
            format!("You no longer follow #{item}.")
        }
    });
    Ok(())
}

/// Shows the news of the items the caller follows and, when asked, marks as read what was shown.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn news(args: NewsArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let news = connection
        .client
        .news(!args.all)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&news, || {
        let mut lines: Vec<String> = news.news.iter().map(news_line).collect();
        if lines.is_empty() {
            lines.push("Nothing new on the items you follow.".to_owned());
        }
        if news.more {
            lines.push("There is older news, which is not shown.".to_owned());
        }
        lines.join("\n")
    });
    if args.read {
        mark_shown(&news, &connection, ctx).await?;
    }
    Ok(())
}

/// Marks as read what was shown: each piece of it when older news was left out, else all up to the
/// event the list was read at.
async fn mark_shown(news: &News, connection: &Connection, ctx: &Context) -> Result<(), Failure> {
    let client = &connection.client;
    let (marked, words) = if news.more {
        let shown = news.news.iter().map(|news| news.event.id()).collect();
        (
            client.read_news(&shown).await,
            "Marked what is shown as read.",
        )
    } else if let Some(through) = news.through {
        (client.read_news_through(through).await, "Marked as read.")
    } else {
        return Ok(());
    };
    marked.map_err(|error| connection.failed(error))?;
    ctx.printer.tell(words);
    Ok(())
}

/// One line for a piece of news: when, who did what, to which item, and which other item it names.
fn news_line(news: &NewsEntry) -> String {
    let when = clock(news.event.at());
    let who = news.by.as_ref().map_or("yw", |by| by.as_str());
    let words = news.event.words();
    let other =
        (news.other.as_ref()).map_or_else(String::new, |other| format!(" ({})", named(other)));
    let read = if news.read { " (read)" } else { "" };
    format!("{when} {who} {words}{other}: {}{read}", named(&news.item))
}

/// An item by its id, its reference when it has one, and its title.
fn named(item: &ItemName) -> String {
    match &item.external_ref {
        Some(reference) => format!("#{} {reference} {}", item.id, item.title),
        None => format!("#{} {}", item.id, item.title),
    }
}
