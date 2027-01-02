//! The text of a description, made of its steps. What a person wrote beside them stays: a step keeps its
//! comments and the form of the fields that say the same.

use std::fmt::Display;

use serde::Deserialize;
use serde_json::{Map, Value as Said};
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value};

use yw_domain::run::machine_pipelines::{DescribedStep, DescriptionDigest, DescriptionDraft};
use yw_domain::run::pipeline::PipelineName;
use yw_run::{Condition, Pipeline, PipelineStep};
use yw_settings_text::sha256_of;

use crate::pipelines::{PipelineFileError, read_pipeline};

/// The fields of a step, in the order that a new one is written in.
const FIELDS: [&str; 11] = [
    "name",
    "does",
    "instructions",
    "question",
    "outcomes",
    "run",
    "expect",
    "when",
    "when_changed",
    "attempts",
    "beside",
];

/// What a step says, by its fields.
type Fields = Map<String, Said>;

/// The steps of a text, whatever they say.
#[derive(Deserialize)]
struct WrittenSteps {
    #[serde(default)]
    steps: Vec<Fields>,
}

/// What the commands of a step have to do where it says nothing of it.
const USUALLY_EXPECTED: &str = "pass";

/// The text that the pipeline `name` is described by when it is as in `draft`.
///
/// # Errors
/// [`PipelineFileError`] when the text that the steps are put into is no TOML. Whether a run can follow what
/// comes of it is not looked at.
pub fn drafted_text(
    name: &PipelineName,
    draft: &DescriptionDraft,
) -> Result<String, PipelineFileError> {
    match draft {
        DescriptionDraft::Text(text) => Ok(text.clone()),
        DescriptionDraft::Steps { of, title, steps } => {
            let text = with_steps(of, title, steps, None)?;
            // The draft may say what only later rules know.
            match read_pipeline(name.clone(), &text) {
                Err(PipelineFileError::Earlier { needed, .. }) => {
                    with_steps(of, title, steps, Some(needed))
                }
                Ok(_) | Err(_) => Ok(text),
            }
        }
    }
}

/// A text that describes `pipeline`.
///
/// # Errors
/// Those of [`drafted_text`].
pub fn text_of_pipeline(pipeline: &Pipeline) -> Result<String, PipelineFileError> {
    let draft = DescriptionDraft::Steps {
        of: String::new(),
        title: pipeline.title().to_owned(),
        steps: pipeline.steps().iter().map(described_step).collect(),
    };
    drafted_text(pipeline.name(), &draft)
}

/// What tells whether the description that says `text` still says the same.
///
/// # Errors
/// The text cannot be digested.
pub fn description_digest(text: &str) -> Result<DescriptionDigest, PipelineFileError> {
    let form = |error: &dyn Display| PipelineFileError::Form(error.to_string());
    let digest = sha256_of(&text).map_err(|error| form(&error))?;
    DescriptionDigest::parse(&digest).map_err(|error| form(&error))
}

/// `step` by its fields, without what is meant when nothing is said.
pub fn described_step(step: &PipelineStep) -> DescribedStep {
    let fields = serde_json::to_value(step).and_then(serde_json::from_value);
    let mut fields: DescribedStep = fields.unwrap_or_else(|error| {
        tracing::debug!(%error, "a step has fields that are not told");
        DescribedStep {
            name: step.name.to_string(),
            does: step.does.kind().to_owned(),
            ..DescribedStep::default()
        }
    });
    fields.expect.take_if(|expect| expect == USUALLY_EXPECTED);
    fields
}

fn with_steps(
    text: &str,
    title: &str,
    steps: &[DescribedStep],
    contract: Option<u32>,
) -> Result<String, PipelineFileError> {
    let form = |error: toml_edit::TomlError| PipelineFileError::Form(error.message().to_owned());
    let mut file: DocumentMut = text.parse().map_err(form)?;
    if contract.is_some() || !file.contains_key("contract") {
        set(
            &mut file,
            "contract",
            i64::from(contract.unwrap_or(1)).into(),
        );
    }
    if file.get("title").and_then(Item::as_str) != Some(title) {
        set(&mut file, "title", title.into());
    }
    let said: Vec<Fields> = toml::from_str::<WrittenSteps>(text)
        .map(|written| written.steps)
        .unwrap_or_default();
    let before = file.remove("steps");
    let before = before.and_then(|before| before.into_array_of_tables().ok());
    let before = before.into_iter().flatten().zip(said);
    let mut before: Vec<Option<(Table, Fields)>> = before.map(Some).collect();
    let mut tables: Vec<Option<(Table, Fields)>> = steps
        .iter()
        .map(|step| before.get_mut(step.was?)?.take())
        .collect();
    for (step, table) in steps.iter().zip(&mut tables) {
        if table.is_none() && step.was.is_none() {
            let of_its_name = |(_, said): &(Table, Fields)| {
                said.get("name") == Some(&Said::from(step.name.as_str()))
            };
            let same = before
                .iter_mut()
                .find(|before| before.as_ref().is_some_and(of_its_name));
            *table = same.and_then(Option::take);
        }
    }
    let mut written = ArrayOfTables::new();
    for (step, table) in steps.iter().zip(tables) {
        let (mut table, said) = table.unwrap_or_default();
        write(step, &mut table, &said);
        print_in_its_new_place(&mut table);
        written.push(table);
    }
    file.insert("steps", Item::ArrayOfTables(written));
    Ok(file.to_string())
}

/// Has `table` and all beneath it printed where it stands now, and not where it was read.
fn print_in_its_new_place(table: &mut Table) {
    table.set_position(None);
    for (_, item) in table.iter_mut() {
        match item {
            Item::Table(beneath) => print_in_its_new_place(beneath),
            Item::ArrayOfTables(all) => all.iter_mut().for_each(print_in_its_new_place),
            Item::None | Item::Value(_) => {}
        }
    }
}

/// Has `table`, which `now` says this, say what `step` does, and leaves each field as it is written that says
/// so already.
fn write(step: &DescribedStep, table: &mut Table, now: &Fields) {
    let Ok(Said::Object(wanted)) = serde_json::to_value(step) else {
        return;
    };
    for field in FIELDS {
        match wanted.get(field) {
            // It is what is meant without it, so a text that says it may go on saying it.
            None if field == "expect"
                && now.get(field).is_some_and(|now| now == USUALLY_EXPECTED) => {}
            None => {
                table.remove(field);
            }
            Some(said)
                if now
                    .get(field)
                    .is_some_and(|now| is_the_same(field, now, said)) => {}
            Some(said) => {
                if let Some(value) = value_of(said) {
                    set(table, field, value);
                }
            }
        }
    }
}

/// Whether `field` means the same by both. The outcomes that a condition allows have no order.
fn is_the_same(field: &str, one: &Said, other: &Said) -> bool {
    let condition = |said: &Said| Condition::deserialize(said).ok();
    one == other
        || (field == "when" && condition(one).is_some_and(|one| condition(other) == Some(one)))
}

/// Puts `value` in the place of what `field` said, with what was written around that.
fn set(table: &mut Table, field: &str, mut value: Value) {
    let Some(item) = table.get_mut(field) else {
        table.insert(field, Item::Value(value));
        return;
    };
    if let Some(before) = item.as_value() {
        *value.decor_mut() = before.decor().clone();
    }
    // The key stays, since the comments above it are its own.
    *item = Item::Value(value);
}

fn value_of(said: &Said) -> Option<Value> {
    match said {
        Said::Null => None,
        Said::Bool(is_so) => Some((*is_so).into()),
        Said::Number(number) => number.as_i64().map(Value::from),
        Said::String(text) => Some(text.as_str().into()),
        Said::Array(values) => {
            let values: Array = values.iter().filter_map(value_of).collect();
            Some(values.into())
        }
        Said::Object(fields) => {
            let fields = fields
                .iter()
                .filter_map(|(field, said)| Some((field.as_str(), value_of(said)?)));
            Some(fields.collect::<InlineTable>().into())
        }
    }
}

#[cfg(test)]
#[path = "pipeline_text_tests.rs"]
mod tests;
