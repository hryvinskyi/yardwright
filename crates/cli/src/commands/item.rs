//! One work item as an agent works on it: `item`, `edit`, `move`, `hold`, `lift`, `note`,
//! `stage`, `drop`, `link`, `unlink` and `history`.

use std::fmt::Write as _;

use yw_client::api::{
    EditRequest, HistoryEvent, HoldRecorded, HoldRequest, HoldUntil, Issue, ItemContext,
    ItemDetail, LinkRequest, MoveRequest, NoteRequest, PageRequest, PublishOutcome, Published,
    ReasonRequest, RelatedItem, StageRequest, UnlinkRequest,
};
use yw_domain::ids::HoldId;

use crate::cli::{
    EditArgs, HistoryArgs, HoldArgs, KeyArgs, LiftArgs, LinkArgs, MoveArgs, NoteArgs, OrNone,
    PageArgs, ReasonArgs, StageArgs, UnlinkArgs,
};
use crate::context::Context;
use crate::failure::Failure;
use crate::output::{claim_text, item_line, status_word};

/// The page a command's `--limit` and `--cursor` ask for.
pub fn page_request(page: PageArgs) -> PageRequest {
    PageRequest {
        limit: page.limit,
        cursor: page.cursor,
    }
}

/// The line that tells a person how to read the page after this one, when there is one.
pub fn next_page_line(command: &str, next: Option<&str>, shrunk: bool) -> Option<String> {
    let next = next?;
    let fewer = if shrunk {
        " (this page holds fewer than asked, to stay small)"
    } else {
        ""
    };
    Some(format!("More{fewer}: yw {command} --cursor {next}"))
}

/// Shows an item as an agent reads it.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn show(args: KeyArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let detail = connection
        .client
        .item(item)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&detail, || detail_text(&detail));
    Ok(())
}

/// An item and its context as lines for a person.
fn detail_text(detail: &ItemDetail) -> String {
    let mut text = item_line(&detail.item);
    if let Some(claim) = &detail.claim {
        let _ = write!(text, "\nClaim: {}", claim_text(claim));
    }
    if let Some(context) = &detail.context {
        context_text(&mut text, context);
    }
    text
}

fn context_text(text: &mut String, context: &ItemContext) {
    let mut fields = vec![format!("stage {}", context.stage)];
    fields.extend(context.severity.map(|severity| severity.to_string()));
    fields.extend(context.module.clone());
    fields.extend(context.environment.clone());
    fields.extend(context.work_type.clone());
    let _ = write!(text, "\n{}", fields.join(", "));
    if !context.summary.is_empty() {
        let _ = write!(text, "\nSummary: {}", context.summary);
    }
    if let Some(parent) = &context.parent {
        let _ = write!(text, "\nPart of {}", related_line(parent));
    }
    if !context.subtasks.is_empty() || context.subtasks_left_out > 0 {
        text.push_str("\nSubtasks");
        if let Some(count) = context.subtask_count {
            let _ = write!(text, ", {} of {} done", count.done, count.of);
        }
        text.push(':');
    }
    for part in &context.subtasks {
        let _ = write!(text, "\n  {}", related_line(part));
    }
    left_out(text, "subtasks", context.subtasks_left_out);
    for blocker in &context.waits_for {
        let _ = write!(text, "\nWaits for {}", related_line(blocker));
    }
    left_out(text, "items it waits for", context.waits_for_left_out);
    for waiting in &context.holds_back {
        let _ = write!(text, "\nHolds back {}", related_line(waiting));
    }
    left_out(text, "items it holds back", context.holds_back_left_out);
    for hold in &context.holds {
        let _ = write!(text, "\nHold {}: {}", hold.id, hold.text);
    }
    left_out(text, "holds", context.holds_left_out);
    for pr in &context.pull_requests {
        let _ = write!(text, "\nPull request {} ({}", pr.pr, pr.state);
        if !pr.deployed_to.is_empty() {
            let _ = write!(text, ", deployed to {}", pr.deployed_to.join(", "));
        }
        text.push(')');
    }
    left_out(text, "pull requests", context.pull_requests_left_out);
    for link in &context.links {
        let _ = write!(text, "\nLink: #{} {} #{}", link.from, link.kind, link.to);
    }
    left_out(text, "links", context.links_left_out);
    for given in &context.evidence {
        let first = given.head.lines().next().unwrap_or_default();
        let _ = write!(text, "\nEvidence by {}: {first}", given.by);
    }
    left_out(text, "pieces of evidence", context.evidence_left_out);
    if !context.notes.is_empty() {
        text.push_str("\nNotes, newest first:");
    }
    for note in &context.notes {
        match &note.tracker_author {
            Some(login) => {
                let _ = write!(text, "\n  {login} on GitHub: {}", note.text);
            }
            None => {
                let _ = write!(text, "\n  {}: {}", note.author, note.text);
            }
        }
    }
    left_out(text, "older notes", context.notes_left_out);
}

/// One line for an item another one relates to: `#12 gh:acme/api#4 Fix billing [open]`, saying so
/// when its tracker closed it.
fn related_line(item: &RelatedItem) -> String {
    let mut line = format!("#{}", item.id);
    if let Some(reference) = &item.external_ref {
        let _ = write!(line, " {reference}");
    }
    let _ = write!(line, " {} [{}", item.title, status_word(item.status));
    if item.closed {
        line.push_str(", closed in the tracker");
    }
    line.push(']');
    line
}

fn left_out(text: &mut String, what: &str, count: usize) {
    if count > 0 {
        let _ = write!(
            text,
            "\n({count} {what} left out; yw item --json shows the same)"
        );
    }
}

/// Changes an item's fields, for a reason.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn edit(args: EditArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let request = EditRequest {
        title: args.title,
        priority: args.priority,
        severity: args.severity.map(|given| given.0),
        module: args.module.map(|given| given.0),
        environment: args.environment.map(|given| given.0),
        work_type: args.work_type.map(|given| given.0),
        summary: args.summary,
        parent: match args.parent {
            Some(OrNone(Some(parent))) => Some(Some(connection.resolve(&parent).await?)),
            Some(OrNone(None)) => Some(None),
            None => None,
        },
        reason: args.reason,
    };
    let edited = connection
        .client
        .edit_item(item, &request)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&edited, || {
        if edited.changes.is_empty() {
            return format!("Nothing changed on #{}.", edited.item.id);
        }
        let fields: Vec<String> = edited
            .changes
            .iter()
            .map(|change| {
                format!(
                    "{} {} → {}",
                    serde_json::to_value(change.field)
                        .ok()
                        .and_then(|name| name.as_str().map(str::to_owned))
                        .unwrap_or_default(),
                    change.before.as_deref().unwrap_or("none"),
                    change.after.as_deref().unwrap_or("none")
                )
            })
            .collect();
        format!("Changed #{}: {}.", edited.item.id, fields.join("; "))
    });
    Ok(())
}

/// Moves an item in the queue, for a reason.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn move_item(args: MoveArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let before = match &args.before {
        Some(key) => Some(connection.resolve(key).await?),
        None => None,
    };
    let after = match &args.after {
        Some(key) => Some(connection.resolve(key).await?),
        None => None,
    };
    let request = MoveRequest {
        before,
        after,
        top: args.top,
        bottom: args.bottom,
        reason: args.reason,
    };
    let moved = connection
        .client
        .move_item(item, &request)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&moved, || {
        if moved.moved {
            format!("Moved #{}.", moved.item)
        } else {
            format!("#{} was there already.", moved.item)
        }
    });
    Ok(())
}

/// Holds an item until something happens, or records the dependency waiting until another item
/// is done means.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn hold(args: HoldArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let until = match (args.until_item, args.reaches, args.until_commit, args.env) {
        (Some(other), Some(reaches), _, _) => HoldUntil::UntilItem {
            item: connection.resolve(&other).await?,
            reaches,
        },
        (_, _, Some((repo, commit)), Some(environment)) => HoldUntil::UntilCommit {
            repo,
            commit,
            environment,
        },
        _ => HoldUntil::NeedsPerson {},
    };
    let request = HoldRequest {
        until,
        text: args.text,
    };
    let recorded = connection
        .client
        .hold(item, &request)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&recorded, || match &recorded {
        HoldRecorded::Hold { hold, .. } => {
            format!("Held #{item} (hold {}): {}.", hold.id, hold.text)
        }
        HoldRecorded::Dependency { dependency } => format!(
            "Waiting until #{} is done is a dependency: #{item} is {}blocked by it.",
            dependency.blocked_by.id,
            if dependency.changed {
                "now "
            } else {
                "already "
            }
        ),
    });
    Ok(())
}

/// Lifts one of an item's holds, for a reason.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn lift(args: LiftArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let lifted = connection
        .client
        .lift(
            item,
            HoldId(args.hold),
            &ReasonRequest {
                reason: args.reason,
            },
        )
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&lifted, || {
        format!("Lifted hold {} of #{}.", lifted.hold, lifted.item)
    });
    Ok(())
}

/// Adds a note to an item.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn note(args: NoteArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let request = NoteRequest {
        text: args.text,
        publish: args.publish,
    };
    let noted = connection
        .client
        .note(item, &request)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&noted, || {
        format!("Noted on #{item} (note {}).", noted.note.id)
    });
    Ok(())
}

/// Moves a claimed item's work to another stage, for a reason.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn stage(args: StageArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let request = StageRequest {
        stage: args.stage,
        reason: args.reason,
        only_from: (!args.if_stage.is_empty()).then_some(args.if_stage),
    };
    let staged = connection
        .client
        .set_stage(item, &request)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&staged, || {
        if staged.from == staged.to {
            format!("#{} stays at {}.", staged.item, staged.to)
        } else {
            format!(
                "#{} moved from {} to {}.",
                staged.item, staged.from, staged.to
            )
        }
    });
    Ok(())
}

/// Drops an open item, for a reason.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn drop(args: ReasonArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let dropped = connection
        .client
        .drop_item(
            item,
            &ReasonRequest {
                reason: args.reason,
            },
        )
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer
        .show(&dropped, || format!("Dropped #{}.", dropped.item));
    Ok(())
}

/// Publishes an item in the project's tracker: opens its issue under the caller's token.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn publish(args: KeyArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let published = connection
        .client
        .publish(item)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&published, || published_text(&published));
    Ok(())
}

/// What publishing an item did, as a sentence.
fn published_text(published: &Published) -> String {
    let id = published.item.id;
    match (&published.issue, published.outcome) {
        (Issue::Opened { reference, .. }, PublishOutcome::Opened) => {
            format!("Published #{id} as {reference}.")
        }
        (Issue::Opened { reference, .. }, _) => format!("#{id} already has its issue {reference}."),
        (Issue::Pending(_), _) => {
            format!("The issue of #{id} is being opened; it follows in a moment.")
        }
    }
}

/// Links an item to another.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn link(args: LinkArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let other = connection.resolve(&args.other).await?;
    let linked = connection
        .client
        .link(
            item,
            &LinkRequest {
                to: other,
                kind: args.kind,
            },
        )
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&linked, || {
        let mut text = format!("Linked #{item} {} #{other}.", linked.link.kind);
        if let Some(dropped) = linked.dropped {
            let _ = write!(text, " #{dropped} is dropped as the newer of the two.");
        }
        text
    });
    Ok(())
}

/// Takes back how an item relates to another, for a reason.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn unlink(args: UnlinkArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let other = connection.resolve(&args.other).await?;
    let request = UnlinkRequest {
        to: other,
        kind: args.kind,
        reason: args.reason,
    };
    let unlinked = connection
        .client
        .unlink(item, &request)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&unlinked, || {
        if unlinked.removed {
            format!("Took back #{item} {} #{other}.", request.kind)
        } else {
            format!(
                "Nothing changed: #{item} has no {} link to #{other}.",
                request.kind
            )
        }
    });
    Ok(())
}

/// Shows a page of an item's history, newest first.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn history(args: HistoryArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let history = connection
        .client
        .history(item, &page_request(args.page))
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&history, || {
        let mut lines: Vec<String> = history.events.iter().map(event_line).collect();
        if lines.is_empty() {
            lines.push("No more history.".to_owned());
        }
        lines.extend(next_page_line(
            &format!("history {item}"),
            history.next.as_deref(),
            history.shrunk,
        ));
        lines.join("\n")
    });
    Ok(())
}

/// One line for an event of an item's history, saying so when only a newer yw reads the event.
fn event_line(event: &HistoryEvent) -> String {
    let when = crate::commands::slot::clock(event.at());
    match event {
        HistoryEvent::Known(_) => format!("{when} {}", event.name()),
        HistoryEvent::Newer(_) => {
            format!("{when} {} (a newer yw reads what it says)", event.name())
        }
    }
}

#[cfg(test)]
mod tests;
