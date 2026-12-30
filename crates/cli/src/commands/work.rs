//! Work items and claims: `status`, `items`, `new`, `search`, `claim`, `takeover`, `release`,
//! `done`, `grant`, `ask-grant` and `revoke-grant`.

pub mod branch;

use std::collections::BTreeSet;
use std::fmt::Write as _;

use time::OffsetDateTime;

use yw_client::api::{
    Announcement, AskOutcome, ClaimKind, ClaimOutcome, ClaimRequest, CreateOutcome, DropPrRequest,
    Ended, EvidenceRequest, Finished, GrantAskRequest, GrantAsked, GrantRequest, HeldItem,
    ItemsQuery, NarrowRequest, NewItem, ReviewRequest, SearchRequest, SimilarAnswerRequest,
    TakeOverRequest, WideAreaState, WideClaim, WideRequest,
};
use yw_domain::grant::GrantDecision;
use yw_domain::ids::ItemId;
use yw_domain::label::LabelName;
use yw_domain::message::Body;
use yw_domain::wide::WideReason;

use crate::cli::{
    AskGrantArgs, ClaimAction, ClaimArgs, DoneArgs, GrantArgs, ItemsArgs, KeyArgs, NarrowArgs,
    NewArgs, ReviewArgs, RevokeGrantArgs, SearchArgs, TakeoverArgs,
};
use crate::commands::items_table;
use crate::commands::paging::{next_page_line, page_request};
use crate::context::Context;
use crate::failure::{Failure, sentence};
use crate::output::{
    base_moved_text, claim_text, escalation_line, item_label, item_line, overlap_line,
};

/// Shows the live and stale claims and the areas they hold.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn status(ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let status = connection
        .client
        .status()
        .await
        .map_err(|error| connection.failed(error))?;
    if let Err(error) = connection
        .state
        .remember_status(&status, OffsetDateTime::now_utc())
    {
        tracing::debug!(error = %error, "the status could not be cached");
    }
    ctx.printer.show(&status, || {
        let mut text = String::new();
        let section = |text: &mut String, title: &str, held: &[HeldItem]| {
            if held.is_empty() {
                return;
            }
            let _ = writeln!(text, "{title}:");
            for entry in held {
                let _ = writeln!(
                    text,
                    "  {} — {}{}",
                    item_line(&entry.item),
                    claim_text(&entry.claim),
                    base_moved_text(&status.moved_bases(entry.item.id))
                );
            }
        };
        section(&mut text, "Live claims", &status.live);
        section(&mut text, "Stale claims", &status.stale);
        if !status.wide.is_empty() {
            let _ = writeln!(
                text,
                "Wide claims (they hold none of their areas; a holder's acknowledgement grants the edit):"
            );
            for wide in &status.wide {
                let _ = writeln!(text, "  {}", wide_line(wide));
            }
        }
        if !status.escalations.is_empty() {
            let _ = writeln!(text, "Escalations waiting for an arbiter:");
            for escalation in &status.escalations {
                let _ = writeln!(text, "  {}", escalation_line(escalation));
            }
        }
        if !status.overlaps.is_empty() {
            let _ = writeln!(
                text,
                "Overlaps (each claim's conversation says which change lands first; the other rebases once it merges):"
            );
            for overlap in &status.overlaps {
                let _ = writeln!(text, "  {}", overlap_line(overlap));
            }
        }
        if text.is_empty() {
            text.push_str("Nobody holds anything.");
        }
        if let Some(since) = status.integration_silent_since {
            let _ = write!(
                text,
                "\nThe integration has been silent since {}: merges complete no claims and pull request statuses go stale until it calls again.",
                crate::commands::slot::clock(since)
            );
        }
        text
    });
    Ok(())
}

/// Lists a page of work items in queue order: all of them, the caller's or a member's, those in
/// one state or at some stages. Or prints every item of the project as a table.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn items(args: ItemsArgs, ctx: &Context) -> Result<(), Failure> {
    if args.all && args.csv {
        return items_table::print(ctx).await;
    }
    let connection = ctx.connect().await?;
    let query = ItemsQuery {
        status: args.status.map(Into::into),
        stage: (!args.stage.is_empty()).then(|| {
            args.stage
                .iter()
                .map(|stage| stage.as_str())
                .collect::<Vec<_>>()
                .join(",")
        }),
        published: (args.published || args.unpublished).then_some(args.published),
        parent: match &args.parent {
            Some(parent) => Some(connection.resolve(parent).await?),
            None => None,
        },
        labels: (!args.labels.is_empty())
            .then(|| args.labels.into_iter().map(|given| given.0).collect()),
        holder: if args.mine {
            Some(connection.me.member.handle.clone())
        } else {
            args.holder
        },
        page: page_request(args.page),
    };
    let answer = connection
        .client
        .items_page(&query)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&answer, || {
        let mut lines: Vec<String> = answer
            .items
            .iter()
            .map(|listed| item_line(&listed.item))
            .collect();
        if lines.is_empty() {
            lines.push("No work items match.".to_owned());
        }
        lines.extend(next_page_line(
            "items",
            answer.next.as_deref(),
            answer.shrunk,
        ));
        lines.join("\n")
    });
    Ok(())
}

/// The code of a creation that waits for answers about similar open items.
const SIMILAR_UNANSWERED: &str = "similar_items_need_answers";

/// Creates an item, or shows the one its reference names. A local item waits until each open item
/// like it is answered: the refusal lists them and prints the command that answers them.
///
/// # Errors
/// The [`Failure`] of the call; one listing the similar open items still unanswered.
pub async fn new(args: NewArgs, ctx: &Context) -> Result<(), Failure> {
    let (external_ref, title) = args
        .named()
        .map_err(|message| Failure::config("invalid_arguments", sentence(&message)))?;
    let connection = ctx.connect().await?;
    let mut answers = Vec::new();
    for (kind, key) in args.answers() {
        answers.push(SimilarAnswerRequest {
            item: connection.resolve(key).await?,
            kind,
        });
    }
    let parent = match &args.parent {
        Some(parent) => Some(connection.resolve(parent).await?),
        None => None,
    };
    let item = NewItem {
        summary: args.summary.clone(),
        severity: args.severity,
        module: args.module.clone(),
        environment: args.environment.clone(),
        work_type: args.work_type.clone(),
        priority: args.priority,
        repo: args.repo.clone(),
        parent,
        labels: args.labels.iter().cloned().collect(),
        publish: args.publish,
        answers,
        ..NewItem::new(external_ref, title)
    };
    let created = connection
        .client
        .create_item(&item)
        .await
        .map_err(|error| connection.failed(error))
        .map_err(|failure| asked_about_similar(failure, &args))?;
    ctx.printer.show(&created, || {
        let line = item_line(&created.item);
        let mut text = match created.outcome {
            Some(CreateOutcome::Same) => format!("Nothing created: the same work is {line}."),
            _ if created.created => format!("Created {line}."),
            _ => format!("Already there: {line}."),
        };
        if let Some(asked) = parent.filter(|_| !created.created) {
            text.push_str(&found_part_of(asked, created.parent));
        }
        if !created.created {
            text.push_str(&found_without(&item.labels, &created.labels));
        }
        text
    });
    Ok(())
}

/// What a creation that found an item says of the item it was asked to be part of.
fn found_part_of(asked: ItemId, parent: Option<ItemId>) -> String {
    match parent {
        Some(parent) if parent == asked => format!(" It is part of #{parent}."),
        Some(parent) => {
            format!(" It did not become part of #{asked}: it is part of #{parent}.")
        }
        None => format!(" It did not become part of #{asked}."),
    }
}

/// What a creation that found an item says of the labels it was asked to have and has not.
fn found_without(asked: &BTreeSet<LabelName>, has: &BTreeSet<LabelName>) -> String {
    let missing: Vec<&str> = asked.difference(has).map(LabelName::as_str).collect();
    let (label, them) = match missing.len() {
        0 => return String::new(),
        1 => ("label", "it"),
        _ => ("labels", "them"),
    };
    let missing = missing.join(", ");
    format!(" It did not get the {label} {missing}: `yw edit --label` puts {them} on.")
}

/// The failure, with the similar open items it names listed and the command that answers them,
/// when it is a creation waiting for those answers.
fn asked_about_similar(mut failure: Failure, args: &NewArgs) -> Failure {
    let Some(details) = failure.details.as_deref() else {
        return failure;
    };
    if failure.code != SIMILAR_UNANSWERED || details.similar.is_empty() {
        return failure;
    }
    let mut text = failure.message.clone();
    for similar in &details.similar {
        let _ = write!(text, "\n  #{}", similar.id);
        if let Some(reference) = &similar.external_ref {
            let _ = write!(text, " {reference}");
        }
        let _ = write!(text, " {}", similar.title);
        if !similar.summary.is_empty() {
            let _ = write!(text, ": {}", similar.summary);
        }
    }
    let ids: Vec<String> = details
        .similar
        .iter()
        .map(|item| item.id.to_string())
        .collect();
    let _ = write!(
        text,
        "\nAnswer each with --same, --follow-up, --sibling, --twin or --differs, such as:\n  {}",
        retry_command(args, &ids)
    );
    failure.message = text;
    failure
}

/// The `yw new` command that sends `args` again with `--differs` for each of `ids`.
fn retry_command(args: &NewArgs, ids: &[String]) -> String {
    let mut words = vec!["yw".to_owned(), "new".to_owned(), quoted(&args.first)];
    let mut flag = |name: &str, value: Option<String>| {
        if let Some(value) = value {
            words.push(format!("--{name}"));
            words.push(quoted(&value));
        }
    };
    flag("summary", args.summary.clone());
    flag(
        "severity",
        args.severity.map(|severity| severity.to_string()),
    );
    flag("module", args.module.clone());
    flag("environment", args.environment.clone());
    flag("work-type", args.work_type.clone());
    flag(
        "priority",
        args.priority.map(|priority| priority.to_string()),
    );
    flag("repo", args.repo.clone());
    flag("parent", args.parent.as_ref().map(ToString::to_string));
    for label in &args.labels {
        flag("label", Some(label.to_string()));
    }
    if args.publish {
        words.push("--publish".to_owned());
    }
    for (answer, key) in args.answers() {
        words.push(format!("--{}", answer.as_str().replace('_', "-")));
        words.push(quoted(&key.to_string()));
    }
    for id in ids {
        words.push("--differs".to_owned());
        words.push(id.clone());
    }
    words.join(" ")
}

/// `text` as one word of a POSIX shell: in single quotes unless it holds only characters no shell
/// reads specially.
fn quoted(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:#@".contains(c));
    if plain && !text.starts_with('#') {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// Finds items by their words and, when the server has a model, by their meaning.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn search(args: SearchArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let found = connection
        .client
        .search(&SearchRequest {
            q: args.phrase,
            limit: args.limit.map(usize::from),
        })
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&found, || {
        if found.items.is_empty() {
            return "No item matches.".to_owned();
        }
        let mut text = String::new();
        for item in &found.items {
            let _ = write!(text, "#{}", item.id);
            if let Some(reference) = &item.external_ref {
                let _ = write!(text, " {reference}");
            }
            let status = serde_json::to_value(item.status)
                .ok()
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default();
            let _ = writeln!(text, " {} [{status}]", item.title);
            if !item.summary.is_empty() {
                let _ = writeln!(text, "  {}", item.summary);
            }
        }
        if found.meaning != "on" {
            text.push_str("Matched by words only: the server has no model to match by meaning.\n");
        }
        if found.shrunk {
            text.push_str("More items matched than fit in one answer.\n");
        }
        text
    });
    Ok(())
}

/// Claims an item with the areas the caller will change, or renews the caller's claim.
///
/// # Errors
/// A refusal naming the member in the way; the [`Failure`] of the call.
pub async fn claim(args: ClaimArgs, ctx: &Context) -> Result<(), Failure> {
    match args.action {
        Some(ClaimAction::Review(review)) => return start_review(review, ctx).await,
        Some(ClaimAction::Narrow(narrow)) => return narrow_claim(narrow, ctx).await,
        None => {}
    }
    let key = args.key.ok_or_else(|| {
        Failure::config(
            "invalid_arguments",
            "Name the work item to claim: yw claim <item>.".to_owned(),
        )
    })?;
    let wide = match args.reason {
        Some(reason) => {
            WideReason::parse(&reason).map_err(|error| {
                Failure::config(
                    "invalid_reason",
                    sentence(&format!("the reason is not valid: {error}")),
                )
            })?;
            Some(WideRequest {
                areas: args.wide,
                reason,
            })
        }
        None => None,
    };
    let connection = ctx.connect().await?;
    let branches = branch::branches(&args.branches, &connection, &connection.me)?;
    let item = connection.resolve(&key).await?;
    let session = connection.session().await?;
    let claimed = connection
        .client
        .claim(
            item,
            &ClaimRequest {
                session_id: session,
                areas: args.areas,
                wide,
                kind: args.debt.then_some(ClaimKind::Debt),
                branches,
            },
        )
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&claimed, || {
        let verb = match claimed.outcome {
            ClaimOutcome::New => "Claimed",
            ClaimOutcome::Renewed => "Renewed your claim on",
        };
        let mut text = format!(
            "{verb} {} ({}).",
            item_label(claimed.item.as_ref(), item),
            claim_text(&claimed.claim)
        );
        if !claimed.blocked_by.is_empty() {
            let blockers: Vec<String> = claimed.blocked_by.iter().map(|b| b.label()).collect();
            let _ = write!(
                text,
                " It is blocked by {}, which is not done yet; check with whoever works on it.",
                blockers.join(", ")
            );
        }
        if !claimed.dropped_areas.is_empty() {
            let dropped: Vec<String> = claimed
                .dropped_areas
                .iter()
                .map(ToString::to_string)
                .collect();
            let _ = write!(text, " No longer held: {}.", dropped.join(", "));
        }
        if let Some(scope) = &claimed.claim.wide {
            let areas: Vec<String> = scope.areas.iter().map(ToString::to_string).collect();
            let _ = write!(
                text,
                " Wide over {}, holding none of them: you may edit where nobody holds the area.",
                areas.join(", ")
            );
        }
        for asked in &claimed.announced {
            text.push_str(&announced_text(asked));
        }
        for pending in &claimed.pending {
            let asked = if pending.asked {
                "yw asked them to hand it over"
            } else {
                "their claim is in review, so yw asks them once it is worked on again"
            };
            let _ = write!(
                text,
                " {} waits for {}'s debt claim on {} to hand it over: {asked}, and tells you when it is yours; do not edit there until then.",
                pending.area,
                pending.holder,
                pending.item.label()
            );
        }
        if !claimed.similar_closed.is_empty() {
            text.push_str(" Closed items like it, worth reading first:");
            for similar in &claimed.similar_closed {
                let _ = write!(text, "\n  {} {}", similar.item.label(), similar.item.title);
                let prs: Vec<String> = similar
                    .pull_requests
                    .iter()
                    .map(|pr| format!("{} ({})", pr.pr, pr.state))
                    .collect();
                if !prs.is_empty() {
                    let _ = write!(text, ": {}", prs.join(", "));
                }
            }
        }
        for inside in &claimed.inside_wide {
            let _ = write!(
                text,
                " {} is in {}'s wide claim on {}",
                inside.area,
                inside.holder,
                inside.item.label()
            );
            match inside.message_id {
                Some(message) => {
                    let _ = write!(
                        text,
                        "; read message {message}: acknowledging it (yw ack {message}) lets {} edit there, so acknowledge it only when your work will change no file there.",
                        inside.holder
                    );
                }
                None => text.push('.'),
            }
        }
        text
    });
    Ok(())
}

/// Gives areas of the caller's claim up; an area another claim waited for moves to it.
///
/// # Errors
/// A refusal when another member holds the item or nobody does, or an area does not resolve; the
/// [`Failure`] of the call.
async fn narrow_claim(args: NarrowArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let narrowed = connection
        .client
        .narrow(item, &NarrowRequest { areas: args.areas })
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&narrowed, || {
        let label = item_label(Some(&narrowed.item), item);
        if narrowed.areas.is_empty() {
            return format!(
                "Your claim on {label} neither held nor waited for those areas; nothing changed ({}).",
                claim_text(&narrowed.claim)
            );
        }
        let given: Vec<String> = narrowed.areas.iter().map(ToString::to_string).collect();
        let mut text = format!(
            "Gave up {} on {label} ({}).",
            given.join(", "),
            claim_text(&narrowed.claim)
        );
        for handed in &narrowed.handed_over {
            let _ = write!(
                text,
                " {} is {}'s now, for {}: list the files you hand over in the conversation that asked for it.",
                handed.area,
                handed.holder,
                handed.to.label()
            );
        }
        text
    });
    Ok(())
}

/// Records a pull request on the caller's claim, which waits in review from then on, or removes
/// one recorded by mistake.
///
/// # Errors
/// A refusal when the caller holds no live claim on the item, another member's claim recorded the
/// pull request, the project lists no repository of it, or the claim did not record the one to
/// remove; the [`Failure`] of the call.
async fn start_review(args: ReviewArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let reviewed = match (args.pr, args.drop_pr) {
        (Some(pr), _) => {
            connection
                .client
                .review(
                    item,
                    &ReviewRequest {
                        pr,
                        more: args.more,
                        head: args.head,
                    },
                )
                .await
        }
        (None, Some(pr)) => connection.client.drop_pr(item, &DropPrRequest { pr }).await,
        (None, None) => {
            return Err(Failure::config(
                "invalid_arguments",
                "Name the pull request to record (--pr) or to remove (--drop-pr).".to_owned(),
            ));
        }
    }
    .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&reviewed, || {
        if !reviewed.claim.in_review() {
            return format!(
                "Your claim on {} is no longer in review: you work on it again, with its areas.",
                item_label(Some(&reviewed.item), item)
            );
        }
        let prs: Vec<String> = reviewed
            .claim
            .review
            .as_ref()
            .map(|review| review.prs.iter().map(ToString::to_string).collect())
            .unwrap_or_default();
        let ends = if reviewed.claim.review.as_ref().is_some_and(|review| review.more) {
            "its merge returns the claim to you for the next pull request"
        } else {
            "the merge of its last pull request completes it"
        };
        format!(
            "Your claim on {} is in review on {}: it never goes stale while the pull request is open, and {ends}. It keeps its areas, except that its tracker moving the item into a state the project hands work on at gives them all up, and an area your work has not touched for the project's idle period is given back; declaring an area again takes it back while it is free.",
            item_label(Some(&reviewed.item), item),
            prs.join(", ")
        )
    });
    Ok(())
}

/// One line for a live wide claim: its item, member, reason and where each area stands.
fn wide_line(wide: &WideClaim) -> String {
    let reason = wide
        .claim
        .wide
        .as_ref()
        .map(|scope| scope.reason.as_str())
        .unwrap_or_default();
    let areas: Vec<String> = wide
        .areas
        .iter()
        .map(|area| match (area.state, &area.holder) {
            (WideAreaState::Granted, Some(holder)) => {
                format!("{} (acknowledged by {holder})", area.area)
            }
            (WideAreaState::Waiting, Some(holder)) => {
                format!("{} (waiting for {holder})", area.area)
            }
            _ => format!("{} (free)", area.area),
        })
        .collect();
    format!(
        "{} — {}: {reason}; {}",
        item_line(&wide.item),
        wide.claim.holder,
        areas.join(", ")
    )
}

/// Takes over another member's stale claim, with the reason given or the one yw writes.
///
/// # Errors
/// A refusal when the claim is not stale; the [`Failure`] of the call.
pub async fn take_over(args: TakeoverArgs, ctx: &Context) -> Result<(), Failure> {
    let reason = args
        .reason
        .as_deref()
        .filter(|text| !text.trim().is_empty())
        .map(Body::parse)
        .transpose()
        .map_err(|error| {
            Failure::config(
                "invalid_reason",
                sentence(&format!("the reason is not valid: {error}")),
            )
        })?;
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let session = connection.session().await?;
    let taken = connection
        .client
        .take_over(
            item,
            &TakeOverRequest {
                session_id: session,
                reason,
                areas: args.areas,
                kind: match (args.debt, args.feature) {
                    (true, _) => Some(ClaimKind::Debt),
                    (_, true) => Some(ClaimKind::Feature),
                    _ => None,
                },
            },
        )
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&taken, || {
        format!(
            "Took over {} from {}; they were told why in their claim's conversation.",
            item_label(taken.item.as_ref(), item),
            taken.previous_holder,
        )
    });
    Ok(())
}

/// Releases the caller's claim.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn release(args: KeyArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let ended = connection
        .client
        .release(item)
        .await
        .map_err(|error| connection.failed(error))?;
    show_ended(ctx, &ended, "Released");
    Ok(())
}

/// Completes the caller's claim, with the evidence a file holds when one is named; an item done
/// already takes the evidence instead.
///
/// # Errors
/// A [`Failure`] for an evidence file that cannot be read; the [`Failure`] of the call.
pub async fn done(args: DoneArgs, ctx: &Context) -> Result<(), Failure> {
    let evidence = match &args.evidence {
        Some(path) => Some(EvidenceRequest {
            evidence: std::fs::read_to_string(path).map_err(|_| {
                Failure::config(
                    "evidence_unreadable",
                    format!(
                        "The evidence file {} cannot be read; name a text file that exists.",
                        path.display()
                    ),
                )
            })?,
        }),
        None => None,
    };
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let Some(evidence) = evidence else {
        let ended = connection
            .client
            .done(item, None)
            .await
            .map_err(|error| connection.failed(error))?;
        show_ended(ctx, &ended, "Completed");
        return Ok(());
    };
    let finished = connection
        .client
        .finish(item, &evidence)
        .await
        .map_err(|error| connection.failed(error))?;
    match &finished {
        Finished::Completed(ended) => show_ended(ctx, ended, "Completed"),
        Finished::EvidenceGiven(given) => ctx.printer.show(given, || {
            if given.recorded {
                format!(
                    "#{} was done already; the evidence is kept on it.",
                    given.item
                )
            } else {
                format!("#{} holds this evidence already.", given.item)
            }
        }),
    }
    Ok(())
}

/// Prints a claim that ended.
pub fn show_ended(ctx: &Context, ended: &Ended, verb: &str) {
    ctx.printer.show(ended, || {
        format!(
            "{verb} {} ({}).",
            item_label(ended.item.as_ref(), ended.claim.item),
            claim_text(&ended.claim)
        )
    });
}

/// Lets another member edit inside an area the caller holds, for the grantee's item.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn grant(args: GrantArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let granted = connection
        .client
        .grant(&GrantRequest {
            item,
            area: args.area,
            to: args.to,
        })
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&granted, || {
        format!(
            "{} may edit in {} for {}.",
            granted.grant.to,
            granted.grant.area,
            item_label(granted.item.as_ref(), granted.grant.item)
        )
    });
    Ok(())
}

/// Revokes a grant; the server decides whether the caller may, as its grantor or an admin.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn revoke_grant(args: RevokeGrantArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let revoked = connection
        .client
        .revoke_grant(args.id)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&revoked, || {
        format!(
            "Revoked grant {}: {} may no longer edit in {} for {}.",
            revoked.grant.id,
            revoked.grant.to,
            revoked.grant.area,
            item_label(None, revoked.grant.item)
        )
    });
    Ok(())
}

/// Asks whoever holds an area for a grant there, for the caller's claim on an item.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn ask_grant(args: AskGrantArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let asked = connection
        .client
        .ask_grant(&GrantAskRequest {
            item,
            area: args.area,
        })
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&asked, || asked_text(&asked));
    Ok(())
}

/// One announcement a wide claim sent, as the claimer reads it: waiting for its holder's
/// acknowledgement, or acknowledged by yw on the holder's behalf as it was sent, and why.
fn announced_text(asked: &Announcement) -> String {
    let areas: Vec<String> = asked.areas.iter().map(ToString::to_string).collect();
    let areas = areas.join(", ");
    let (to, message) = (&asked.to, asked.message_id);
    match &asked.acked_by_dibs {
        None => format!(
            " Asked {to} to acknowledge (message {message}) for {areas}; your edits there wait for it."
        ),
        Some(code) => {
            let why = asked.yw_ack().and_then(GrantDecision::why).map_or_else(
                || format!("for a reason this yw does not know ({code})"),
                |why| format!("because {why}"),
            );
            format!(
                " yw acknowledged the announcement to {to} (message {message}) on their behalf, {why}: you may edit {areas} now."
            )
        }
    }
}

/// What asking for a grant came to, as a sentence.
fn asked_text(asked: &GrantAsked) -> String {
    let area = &asked.area;
    let item = asked.item.label();
    let holder = asked
        .holder
        .as_ref()
        .map_or_else(|| "its holder".to_owned(), ToString::to_string);
    let holder_item = asked
        .holder_item
        .as_ref()
        .map_or_else(String::new, |named| format!(" on {}", named.label()));
    match asked.outcome {
        AskOutcome::Asked => {
            let thread = asked
                .thread_id
                .map_or_else(String::new, |thread| format!(" (conversation {thread})"));
            format!(
                "Asked {holder}, whose claim{holder_item} holds {area}, for a grant there for {item}{thread}. Their answer arrives in that conversation; do not edit in {area} until they grant it."
            )
        }
        AskOutcome::Free => {
            format!("Nobody holds {area} through a live claim: no grant is needed for {item}.")
        }
        AskOutcome::Own => format!("Your own claim holds {area}: no grant is needed."),
        AskOutcome::Granted => match asked.grant_id {
            Some(grant) => {
                let why = asked.decision().and_then(GrantDecision::why).map_or_else(
                    || {
                        format!(
                            "for a reason this yw does not know ({})",
                            asked.decided.as_deref().unwrap_or("none given")
                        )
                    },
                    |why| format!("because {why}"),
                );
                format!(
                    "yw granted you edits in {area} for {item} on {holder}'s behalf, {why} (grant {grant}). You may edit there now."
                )
            }
            None => format!("{holder} already granted you edits in {area} for {item}."),
        },
    }
}

#[cfg(test)]
mod tests;
