//! Answers from local files with the published commit that these lie on.

use serde::Serialize;
use yw_code_graph::{Graph, Over, Result, View};
use yw_code_model::answer::Answer;

/// An answer from the files of a checkout.
#[derive(Debug, Serialize)]
pub struct Based<T> {
    /// The answer. Its `base` is the restored commit.
    #[serde(flatten)]
    pub answer: Answer<T>,
    /// The restored commit under the files, and how these differ from it; none when none was restored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restored: Option<Over>,
}

/// Names the published commit that the files of an answer lie on.
///
/// # Errors
/// [`yw_code_graph::Error`] when the checkout or the index cannot be read.
pub fn based<T>(graph: &Graph, view: &View, mut answer: Answer<T>) -> Result<Based<T>> {
    let restored = graph.over(view)?;
    answer.base = restored.as_ref().map(|over| over.published.version.clone());
    Ok(Based { answer, restored })
}
