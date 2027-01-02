//! Finding the notes of a project: the file of the index, the use cases over it, and the model.
//!
//! The index is worked out from the documents in the database and holds nothing else. A server whose file cannot
//! be used serves everything but the search, and one that begins with an empty file fills it by itself.

use std::path::Path;
use std::sync::Arc;

use thiserror::Error;

use yw_knowledge::{
    CheckLinks, Dependencies, FindRelated, Index, IndexError, IndexNotes, SearchNotes,
};

use crate::error::ApiError;
use crate::hold::{DatabaseHold, HoldError};

mod model;

pub use model::NotesModel;

/// Whether this server finds notes.
#[derive(Clone, Default)]
pub enum KnowledgeSearch {
    /// It was told not to.
    #[default]
    Off,
    /// The file of its index cannot be used.
    Unusable,
    /// It does.
    On(Arc<Knowledge>),
}

/// The use cases over the index, whose file no other server uses meanwhile.
pub struct Knowledge {
    pub(crate) search: SearchNotes,
    pub(crate) related: FindRelated,
    deps: Dependencies,
    _hold: DatabaseHold,
}

/// Why the file of the index cannot be used.
#[derive(Debug, Error)]
enum OpenError {
    #[error(transparent)]
    Hold(#[from] HoldError),
    #[error(transparent)]
    Index(#[from] IndexError),
}

impl KnowledgeSearch {
    /// The use cases over the index.
    ///
    /// # Errors
    /// `knowledge_search_unavailable` with what the caller can have done about it.
    pub fn knowledge(&self) -> Result<&Knowledge, ApiError> {
        match self {
            Self::Off => Err(ApiError::knowledge_search_off()),
            Self::Unusable => Err(ApiError::knowledge_search_unusable()),
            Self::On(knowledge) => Ok(knowledge),
        }
    }

    /// Keeps the index in this file, which is made when there is none. When the file cannot be used, the log
    /// says why.
    pub fn open(app: &yw_app::Dependencies, file: &Path, model: Arc<NotesModel>) -> Self {
        match Knowledge::open(app, file, model) {
            Ok((knowledge, was_thrown_away)) => {
                if was_thrown_away {
                    tracing::warn!(file = %file.display(), "the index of the notes was damaged or of another version and is made anew");
                }
                tracing::info!(file = %file.display(), "the index of the notes is kept");
                Self::On(Arc::new(knowledge))
            }
            Err(error) => {
                tracing::error!(
                    file = %file.display(),
                    error = %error,
                    cause = ?error,
                    "the file named by YW_KNOWLEDGE_DATABASE cannot be used, and everything but the search of notes is served"
                );
                Self::Unusable
            }
        }
    }
}

impl Knowledge {
    fn open(
        app: &yw_app::Dependencies,
        file: &Path,
        model: Arc<NotesModel>,
    ) -> Result<(Self, bool), OpenError> {
        let hold = DatabaseHold::take(file)?;
        let (index, was_thrown_away) = Index::open(file)?;
        let deps = Dependencies::new(app, index, model);
        let knowledge = Self {
            search: SearchNotes::new(&deps),
            related: FindRelated::new(&deps),
            deps,
            _hold: hold,
        };
        Ok((knowledge, was_thrown_away))
    }

    /// The work that keeps the index as the notes are. One task does it.
    pub fn indexing(&self) -> IndexNotes {
        IndexNotes::new(&self.deps)
    }

    /// The work that looks at the links in the notes. The same task does it.
    pub fn link_checks(&self) -> CheckLinks {
        CheckLinks::new(&self.deps)
    }
}
