//! Which pipeline a run follows when it starts, as the file of the run settings and the labels of the
//! work item say. The descriptions themselves lie in files of their own, which reading this one never
//! opens.

use std::collections::BTreeSet;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use yw_domain::label::as_it_reads;
use yw_domain::run::pipeline::PipelineName;
use yw_domain::tracker::IssueLabel;

use super::SettingsError;

/// Which pipeline a run follows, as far as it is known before anybody asks for the item's labels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineChoice {
    /// This one, whatever labels the item has.
    Known(PipelineName),
    /// The labels of the item say: [`Pipelines::by_labels`] answers once they are known.
    ByLabels,
}

/// Which pipeline the runs of items with a label follow.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabelledPipeline {
    /// The label, of the item in yw or of its issue on GitHub. Neither case nor the number of spaces tells
    /// two labels apart.
    pub label: IssueLabel,
    /// The name of the pipeline: `feature`, or that of a file `.git/yw/pipelines/<name>.toml`.
    #[serde(rename = "use")]
    pub pipeline: PipelineName,
}

/// What the file says of pipelines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pipelines {
    /// The one of an item without a label of the rows.
    otherwise: PipelineName,
    /// The rows, in the order of the file: the first that fits an item counts.
    by_label: Vec<LabelledPipeline>,
}

/// What a file says that has not a word of pipelines: every run follows the usual one.
impl Default for Pipelines {
    fn default() -> Self {
        Self {
            otherwise: PipelineName::feature(),
            by_label: Vec::new(),
        }
    }
}

impl Pipelines {
    /// Those of the `rows` for a label, and the one of the `line` for the rest: the usual one when the
    /// file has no such line.
    ///
    /// # Errors
    /// [`SettingsError`] naming the first rule broken.
    pub(super) fn read(
        line: Option<toml::Value>,
        rows: Option<toml::Value>,
    ) -> Result<Self, SettingsError> {
        let otherwise: Option<PipelineName> = part("run.pipeline", line)?;
        let by_label: Vec<LabelledPipeline> = part("run.pipelines", rows)?.unwrap_or_default();
        let mut labels = BTreeSet::new();
        for LabelledPipeline { label, .. } in &by_label {
            if !labels.insert(as_it_reads(label.as_str())) {
                return Err(SettingsError::SameLabel(label.to_string()));
            }
        }
        Ok(Self {
            otherwise: otherwise.unwrap_or_else(PipelineName::feature),
            by_label,
        })
    }

    /// The pipeline of a run whose command line named `asked`, if it named one. That comes before
    /// everything the file says, and the labels of the item are asked for only where the file has a row
    /// for one.
    pub fn choice(&self, asked: Option<&PipelineName>) -> PipelineChoice {
        match asked {
            Some(asked) => PipelineChoice::Known(asked.clone()),
            None if self.by_label.is_empty() => PipelineChoice::Known(self.otherwise.clone()),
            None => PipelineChoice::ByLabels,
        }
    }

    /// The pipeline of a run of an item with these `labels`: that of the first row whose label the item
    /// has, or else the one the file names for every run, or else the usual one.
    pub fn by_labels(&self, labels: &[String]) -> PipelineName {
        let labels: BTreeSet<String> = labels.iter().map(|label| as_it_reads(label)).collect();
        self.by_label
            .iter()
            .find(|row| labels.contains(&as_it_reads(row.label.as_str())))
            .map_or(&self.otherwise, |row| &row.pipeline)
            .clone()
    }

    /// The pipeline of a run of an item with these `labels`, whatever others it turns out to have:
    /// that of the first row of the file, when the item has its label. `None` while a label nobody read
    /// yet could lead the run elsewhere.
    pub fn settled_by(&self, labels: &[String]) -> Option<PipelineName> {
        let first = self.by_label.first()?;
        let wanted = as_it_reads(first.label.as_str());
        labels
            .iter()
            .any(|label| as_it_reads(label) == wanted)
            .then(|| first.pipeline.clone())
    }

    /// The pipeline of a run of an item that no row leads elsewhere.
    pub const fn otherwise(&self) -> &PipelineName {
        &self.otherwise
    }

    /// The rows that lead items to a pipeline by a label, in the order of the file.
    pub fn labelled(&self) -> &[LabelledPipeline] {
        &self.by_label
    }
}

/// What the file says at `place`; nothing where it has no such place.
fn part<T: DeserializeOwned>(
    place: &str,
    said: Option<toml::Value>,
) -> Result<Option<T>, SettingsError> {
    let read = said.map(toml::Value::try_into).transpose();
    read.map_err(|error| SettingsError::Form(format!("{place}: {}", error.message())))
}
