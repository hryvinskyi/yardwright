//! The project's labels: `label`.

use yw_client::api::{LabelDeleted, ProjectLabel, SaveLabelRequest};
use yw_domain::label::LabelName;

use crate::cli::LabelArgs;
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// Shows the project's labels, or makes, changes or deletes the one named.
///
/// # Errors
/// The [`Failure`] of a call.
pub async fn label(args: LabelArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let kept = (connection.client.labels().await).map_err(|error| connection.failed(error))?;
    let Some(name) = &args.name else {
        ctx.printer.show(&kept, || list_text(&kept.labels));
        return Ok(());
    };
    let called = |name: &LabelName| kept.labels.iter().find(|label| label.name == *name);
    if args.delete {
        let known = called(name).is_some();
        let deleted = delete(name, known, &connection).await?;
        ctx.printer
            .show(&deleted, || deleted_text(name, known, &deleted));
        return Ok(());
    }
    // A label that was renamed so already is known by its new name.
    let known = called(name).or_else(|| args.rename.as_ref().and_then(called));
    let saved = save(name, &args, known, &connection).await?;
    ctx.printer.show(&saved, || saved_text(known, &saved));
    Ok(())
}

async fn delete(
    name: &LabelName,
    known: bool,
    connection: &Connection,
) -> Result<LabelDeleted, Failure> {
    if !known {
        return Ok(LabelDeleted { items: 0 });
    }
    (connection.client.delete_label(name).await).map_err(|error| connection.failed(error))
}

/// Makes the label, or gives the one of that name what is asked, and says what it is then.
async fn save(
    name: &LabelName,
    args: &LabelArgs,
    known: Option<&ProjectLabel>,
    connection: &Connection,
) -> Result<ProjectLabel, Failure> {
    let saved = ProjectLabel {
        name: args.rename.as_ref().unwrap_or(name).clone(),
        colour: (args.colour.or(known.map(|label| label.colour))).unwrap_or_default(),
        items: known.map_or(0, |label| label.items),
    };
    if known != Some(&saved) {
        let is_change = known.is_some() || args.rename.is_some();
        let request = SaveLabelRequest {
            name: saved.name.clone(),
            colour: args.colour,
            instead_of: is_change.then(|| name.clone()),
        };
        (connection.client.save_label(&request).await).map_err(|error| connection.failed(error))?;
    }
    Ok(saved)
}

fn list_text(labels: &[ProjectLabel]) -> String {
    if labels.is_empty() {
        return "The project has no labels yet; `yw label <name>` makes one.".to_owned();
    }
    let lines: Vec<String> = labels.iter().map(line).collect();
    lines.join("\n")
}

/// What a label is after the call, said by whether the call made it, changed it or found it so.
fn saved_text(before: Option<&ProjectLabel>, saved: &ProjectLabel) -> String {
    match before {
        None => format!("Made the label {} ({}).", saved.name, saved.colour.as_str()),
        Some(before) if before == saved => format!("Nothing changed: {}.", line(saved)),
        Some(before) => format!("Changed the label {}: {}.", before.name, line(saved)),
    }
}

fn deleted_text(name: &LabelName, known: bool, deleted: &LabelDeleted) -> String {
    if known {
        let items = items(deleted.items);
        format!("The label {name} is deleted. It was on {items}.")
    } else {
        format!("Nothing to delete: the project has no label {name}.")
    }
}

/// One line for a label: `bug (red), on 3 items`.
fn line(label: &ProjectLabel) -> String {
    let (name, colour) = (&label.name, label.colour.as_str());
    format!("{name} ({colour}), on {}", items(label.items))
}

fn items(count: u64) -> String {
    match count {
        0 => "no item".to_owned(),
        1 => "1 item".to_owned(),
        _ => format!("{count} items"),
    }
}
