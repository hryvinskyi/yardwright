//! One work item as an agent works on it: `item`, `edit`, `move`, `hold`, `lift`, `stage`, `qa`,
//! `drop`, `link`, `unlink` and `history`.

use std::fmt::Write as _;

use yw_client::api::{
    EditRequest, HistoryEvent, HoldRecorded, HoldRequest, HoldUntil, Issue, ItemContext,
    ItemDetail, ItemNote, ItemQa, LinkRequest, MoveRequest, PublishOutcome, Published, QaRecorded,
    QaRequest, ReasonRequest, RelatedItem, StageRequest, UnlinkRequest,
};
use yw_domain::handle::Handle;
use yw_domain::ids::{HoldId, ItemId};
use yw_domain::item::QaStanding;
use yw_domain::label::LabelName;

use super::files::file_text;
use super::paging::{next_page_line, page_request};
use crate::cli::{
    EditArgs, HistoryArgs, HoldArgs, KeyArgs, LiftArgs, LinkArgs, MoveArgs, OrNone, QaArgs,
    ReasonArgs, StageArgs, UnlinkArgs,
};
use crate::context::Context;
use crate::failure::Failure;
use crate::output::{claim_text, item_line, status_word};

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
        context_text(&mut text, detail.item.id, context);
        if !context.files.is_empty() || context.notes.iter().any(|note| !note.files.is_empty()) {
            let item = detail.item.id;
            let _ = write!(text, "\nRead a file: yw file get {item} <file> --to <path>");
        }
    }
    text
}

fn context_text(text: &mut String, item: ItemId, context: &ItemContext) {
    let mut fields = vec![format!("stage {}", context.stage)];
    fields.extend(context.severity.map(|severity| severity.to_string()));
    fields.extend(context.module.clone());
    fields.extend(context.environment.clone());
    fields.extend(context.work_type.clone());
    let _ = write!(text, "\n{}", fields.join(", "));
    if !context.labels.is_empty() {
        let names: Vec<&str> = context.labels.iter().map(LabelName::as_str).collect();
        let _ = write!(text, "\nLabels: {}", names.join(", "));
    }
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
    if let Some(qa) = &context.qa {
        let _ = write!(text, "\n{}", qa_line(qa));
    }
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
    for file in &context.files {
        let _ = write!(text, "\nAttached by {}: {}", file.by, file_text(file));
    }
    if context.files_left_out > 0 {
        let _ = write!(
            text,
            "\n({} files left out; yw file list {item} shows every one)",
            context.files_left_out
        );
    }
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
        note_text(text, note);
    }
    left_out(text, "older notes", context.notes_left_out);
}

/// What the last check of an item's work came to, saying so when it no longer speaks of the work
/// as it stands: `QA passed at 3f2a91c, by alice: Totals match`.
fn qa_line(qa: &ItemQa) -> String {
    let mut line = format!("QA {}", qa.result);
    if let Some(commit) = &qa.commit {
        let short: String = commit.as_str().chars().take(7).collect();
        let _ = write!(line, " at {short}");
    }
    let _ = write!(line, ", by {}: {}", qa.by, qa.summary);
    line.push_str(match qa.standing {
        QaStanding::Current => "",
        QaStanding::OtherCommit => " (the pull request is at another commit)",
        QaStanding::WentBack => " (the work went back since)",
    });
    line
}

/// A note with its number, which `yw note` and `yw react` name it by, the reactions to it and the
/// files it shows.
fn note_text(text: &mut String, note: &ItemNote) {
    let _ = match &note.tracker_author {
        Some(login) => write!(text, "\n  note {}, {login} on GitHub", note.id),
        None => write!(text, "\n  note {}, {}", note.id, note.author),
    };
    if note.edited_at.is_some() {
        text.push_str(", edited");
    }
    let _ = write!(text, ": {}", note.text);
    let reactions: Vec<String> = (note.reactions.iter())
        .map(|given| {
            let by: Vec<&str> = given.by.iter().map(Handle::as_str).collect();
            format!("{}: {}", given.reaction, by.join(", "))
        })
        .collect();
    if !reactions.is_empty() {
        let _ = write!(text, "\n    {}", reactions.join("; "));
    }
    for file in &note.files {
        let _ = write!(text, "\n    with {}", file_text(file));
    }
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
        add_labels: args.add_labels.into_iter().collect(),
        remove_labels: args.remove_labels.into_iter().collect(),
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
        key: None,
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

/// Records what a check of an item's work came to, beside its stage.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn qa(args: QaArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let request = QaRequest {
        result: args.result,
        commit: args.commit,
        summary: args.summary,
        needs_person: args.needs_person,
    };
    let recorded = connection
        .client
        .tell_qa(item, &request)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&recorded, || qa_recorded_text(&recorded));
    Ok(())
}

/// What recording a check did, as a sentence.
fn qa_recorded_text(recorded: &QaRecorded) -> String {
    let item = recorded.item;
    if recorded.existing {
        let mut text = format!("Nothing changed: this outcome of #{item} is recorded already.");
        if recorded.outcome.commit.is_none() {
            text.push_str(" If the work was checked again, name the commit with --commit.");
        }
        return text;
    }
    let mut text = format!("Recorded for #{item}: QA {}.", recorded.outcome.result);
    if let Some(hold) = recorded.outcome.hold {
        let _ = write!(text, " It waits for a person under hold {hold}.");
    }
    text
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
