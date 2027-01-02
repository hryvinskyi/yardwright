//! The text of a description, made of its steps. What a person wrote beside them stays: a step keeps its
//! comments and the form of the fields that say the same.

use std::fmt::Display;

use serde_json::{Map, Value as Said};
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value};

use yw_domain::run::machine_pipelines::{DescribedStep, DescriptionDigest, DescriptionDraft};
use yw_domain::run::pipeline::PipelineName;
use yw_run::{Pipeline, PipelineStep};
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
    let before = file.remove("steps");
    let before = before.and_then(|before| before.into_array_of_tables().ok());
    let mut before: Vec<_> = before.into_iter().flatten().collect();
    let mut tables = ArrayOfTables::new();
    for step in steps {
        let is_same =
            |table: &Table| table.get("name").and_then(Item::as_str) == Some(step.name.as_str());
        let mut table = before
            .iter()
            .position(is_same)
            .map_or_else(Table::new, |at| before.remove(at));
        write(step, &mut table);
        // It is printed in its new place.
        table.set_position(None);
        tables.push(table);
    }
    file.insert("steps", Item::ArrayOfTables(tables));
    Ok(file.to_string())
}

/// Has `table` say what `step` does, and leaves each field as it is written that says so already.
fn write(step: &DescribedStep, table: &mut Table) {
    let Ok(Said::Object(wanted)) = serde_json::to_value(step) else {
        return;
    };
    let now: Map<String, Said> =
        toml::from_str::<Map<String, Said>>(&table.to_string()).unwrap_or_default();
    for field in FIELDS {
        match wanted.get(field) {
            // It is what is meant without it, so a text that says it may go on saying it.
            None if field == "expect"
                && now.get(field).is_some_and(|now| now == USUALLY_EXPECTED) => {}
            None => {
                table.remove(field);
            }
            Some(said) if now.get(field) == Some(said) => {}
            Some(said) => {
                if let Some(value) = value_of(said) {
                    set(table, field, value);
                }
            }
        }
    }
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
