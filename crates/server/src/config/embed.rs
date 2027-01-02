//! Where the files of the embedding models are, and how many threads the work of one may take.

use std::num::NonZeroUsize;
use std::path::PathBuf;

use super::ConfigError;

/// A local embedding model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbedConfig {
    /// The directory holding the model's files.
    pub dir: PathBuf,
    /// How many threads the model's work takes; half the cores when not set.
    pub threads: Option<NonZeroUsize>,
}

/// The models of the server. What has none is found by its words alone.
pub(super) struct Models {
    /// Matches items and definitions of code.
    pub items: Option<EmbedConfig>,
    /// Finds notes.
    pub notes: Option<EmbedConfig>,
}

/// The models whose directories `YW_EMBED_MODEL_DIR` and `YW_KNOWLEDGE_MODEL_DIR` name.
///
/// # Errors
/// [`ConfigError::Invalid`] when `YW_EMBED_THREADS` is not a whole number of at least one;
/// [`ConfigError::Missing`] when it is set without a model.
pub(super) fn parse_models(get: &impl Fn(&str) -> Option<String>) -> Result<Models, ConfigError> {
    let threads = get("YW_EMBED_THREADS")
        .map(|text| {
            text.trim()
                .parse::<NonZeroUsize>()
                .map_err(|_| ConfigError::Invalid {
                    var: "YW_EMBED_THREADS",
                    reason: "it is a whole number of at least 1".to_owned(),
                })
        })
        .transpose()?;
    let model = |var| {
        get(var).map(|dir| EmbedConfig {
            dir: PathBuf::from(dir.trim()),
            threads,
        })
    };
    let models = Models {
        items: model("YW_EMBED_MODEL_DIR"),
        notes: model("YW_KNOWLEDGE_MODEL_DIR"),
    };
    if threads.is_some() && models.items.is_none() && models.notes.is_none() {
        return Err(ConfigError::Missing {
            var: "YW_EMBED_MODEL_DIR",
            hint: "YW_EMBED_THREADS needs the directory of an embedding model's files, here or in YW_KNOWLEDGE_MODEL_DIR",
        });
    }
    Ok(models)
}
