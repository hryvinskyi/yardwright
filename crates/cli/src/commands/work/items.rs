//! The items of a project: `items`, `new` and `search`.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use yw_client::api::{CreateOutcome, ItemsQuery, NewItem, SearchRequest, SimilarAnswerRequest};
use yw_domain::ids::ItemId;
use yw_domain::label::LabelName;

use crate::cli::{ItemsArgs, NewArgs, SearchArgs};
use crate::commands::items_table;
use crate::commands::paging::{next_page_line, page_request};
use crate::context::Context;
use crate::failure::{Failure, sentence};
use crate::output::item_line;
use crate::shell_words::quoted;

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
        let come_by = if created.created {
            "Created"
        } else {
            "Already there:"
        };
        let mut text = match created.outcome {
            Some(CreateOutcome::Same) => format!("Nothing created: the same work is {line}."),
            Some(CreateOutcome::Created | CreateOutcome::Existing) | None => {
                format!("{come_by} {line}.")
            }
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

#[cfg(test)]
mod tests;
