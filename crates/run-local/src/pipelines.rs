//! Reading the file in which the owner of a machine describes a pipeline.
//!
//! The file names commands that run as the person, so it lies where no branch can carry it. It is read
//! here as text: whoever finds it says which file that was.

use serde::Deserialize;
use thiserror::Error;

use yw_domain::run::pipeline::PipelineName;
use yw_run::{Pipeline, PipelineError, PipelineStep};

/// The field that says which rules the file is written for.
const CONTRACT: &str = "contract";

/// Why a file describes no pipeline that this yw follows.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PipelineFileError {
    /// It does not say which rules it is written for, so nobody can tell what it means.
    #[error(
        "contract is required: 'contract = {}' says which rules the file is written for",
        Pipeline::CONTRACT
    )]
    NoContract,
    /// It is written for rules this yw does not know.
    #[error(
        "it is written for contract {0}, and this yw knows contract {known}",
        known = Pipeline::CONTRACT
    )]
    Contract(i64),
    /// The text is not the table asked for.
    #[error("{0}")]
    Form(String),
    /// A step says what no step says.
    #[error("step {step}: {rule}")]
    Step {
        /// The step by its name, or by its number, from 1, where it has none.
        step: String,
        /// The rule it breaks.
        rule: String,
    },
    /// The steps make no pipeline together.
    #[error(transparent)]
    Rule(#[from] PipelineError),
}

/// The file without the version of its rules.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Described {
    title: String,
    #[serde(default)]
    steps: Vec<toml::Table>,
}

/// The pipeline `name` that `text` describes. The file's own name is the name of the pipeline.
///
/// # Errors
/// [`PipelineFileError`] with the step and the rule it breaks. That a file is written for other rules
/// than this yw knows comes before everything else that is wrong with it.
pub fn read_pipeline(name: PipelineName, text: &str) -> Result<Pipeline, PipelineFileError> {
    let form = |error: toml::de::Error| PipelineFileError::Form(error.message().to_owned());
    let mut file: toml::Table = toml::from_str(text).map_err(form)?;
    let contract = file
        .remove(CONTRACT)
        .and_then(|contract| contract.as_integer())
        .ok_or(PipelineFileError::NoContract)?;
    if contract != i64::from(Pipeline::CONTRACT) {
        return Err(PipelineFileError::Contract(contract));
    }
    let Described { title, steps } = file.try_into().map_err(form)?;
    let steps = steps.into_iter().zip(1..).map(read_step);
    let steps = steps.collect::<Result<_, _>>()?;
    Ok(Pipeline::new(name, title, steps)?)
}

/// One step of the file and its number.
fn read_step((step, number): (toml::Table, usize)) -> Result<PipelineStep, PipelineFileError> {
    let name = step.get("name").and_then(toml::Value::as_str);
    let named = name.map_or_else(|| number.to_string(), |name| format!("'{name}'"));
    step.try_into().map_err(|error: toml::de::Error| {
        // A rule about steps names the step itself; what is wrong with the form of one does not.
        let said = error.message();
        let rule = said
            .strip_prefix(&format!("step {named}: "))
            .unwrap_or(said);
        PipelineFileError::Step {
            step: named.clone(),
            rule: rule.to_owned(),
        }
    })
}
