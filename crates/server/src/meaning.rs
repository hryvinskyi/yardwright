//! Whether the server matches items by meaning: the local embedding model loaded from the
//! directory the configuration names, or matching by words alone when there is none or its files
//! do not check out. Either way the server serves; the log says which, and why.

#[cfg(feature = "embed")]
use std::num::NonZeroUsize;
#[cfg(feature = "embed")]
use std::sync::Arc;

#[cfg(feature = "embed")]
use yw_app::ports::Embedder;
use yw_app::ports::Meaning;
#[cfg(feature = "embed")]
use yw_embed_candle::{CandleEmbedder, FOR_ITEMS, default_threads};

use crate::config::EmbedConfig;

/// Matching by meaning as `embed` sets it up. It reads and checks the model's files, some 130 MB,
/// so it runs off the async runtime, once, at start-up.
pub fn meaning(embed: Option<&EmbedConfig>) -> Meaning {
    match embed {
        Some(embed) => load(embed),
        None => {
            tracing::info!(
                "matching by meaning is off; set YW_EMBED_MODEL_DIR to the directory of the embedding model's files to turn it on"
            );
            Meaning::Off
        }
    }
}

/// The model loaded from `embed.dir` on `embed.threads` threads, half the cores when not set.
#[cfg(feature = "embed")]
fn load(embed: &EmbedConfig) -> Meaning {
    let threads = threads(embed);
    match CandleEmbedder::load(FOR_ITEMS, &embed.dir, threads) {
        Ok(embedder) => {
            tracing::info!(
                model = %embedder.model(),
                threads = threads.get(),
                "matching by meaning is on"
            );
            Meaning::On(Arc::new(embedder))
        }
        Err(error) => {
            tracing::warn!(
                dir = %embed.dir.display(),
                error = %error,
                cause = ?error,
                "matching by meaning is off; the model directory cannot be used"
            );
            Meaning::Off
        }
    }
}

/// How many threads the model works on.
#[cfg(feature = "embed")]
pub(crate) fn threads(embed: &EmbedConfig) -> NonZeroUsize {
    embed.threads.unwrap_or_else(|| {
        default_threads(std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN))
    })
}

/// A build without the model matches by words, whatever the configuration names.
#[cfg(not(feature = "embed"))]
fn load(embed: &EmbedConfig) -> Meaning {
    tracing::warn!(
        dir = %embed.dir.display(),
        "matching by meaning is off; this build of the server carries no embedding model"
    );
    Meaning::Off
}
