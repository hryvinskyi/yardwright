//! What makes vectors of questions and notes.

use async_trait::async_trait;

use yw_app::ports::{EmbedError, Vector};

/// The model by which notes are found by what they mean. It is large, so it is loaded only when a project has
/// notes.
#[async_trait]
pub trait Meanings: Send + Sync {
    /// Where it stands now.
    fn standing(&self) -> Standing;

    /// Loads it, when it is [`Standing::NotYet`]. That takes seconds.
    async fn load(&self);

    /// The vector of a question; `None` when it did not come in time. Somebody waits for the answer, and the
    /// words of the question find something without it.
    ///
    /// # Errors
    /// [`EmbedError`] when the model fails.
    async fn of_question(&self, question: &str) -> Result<Option<Vector>, EmbedError>;

    /// One vector for each opening of a section, in their order.
    ///
    /// # Errors
    /// [`EmbedError`] when the model fails.
    async fn of_openings(&self, openings: &[String]) -> Result<Vec<Vector>, EmbedError>;
}

/// Whether there is a model.
#[derive(Debug, Clone, PartialEq)]
pub enum Standing {
    /// This server has none.
    Off,
    /// It has one that is not loaded yet.
    NotYet,
    /// Its files cannot be used.
    Failed,
    /// It is loaded.
    On(Model),
}

/// A model that is loaded.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// Its name and version: vectors of two models are never compared.
    pub id: String,
    /// The least cosine at which a section answers a question.
    pub least_cosine: f64,
}
