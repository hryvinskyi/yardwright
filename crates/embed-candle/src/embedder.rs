//! A model loaded and run: its tokenizer and its network, on a thread pool of its own.

use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use candle_core::{D, DType, Device, IndexOp, Tensor};
use candle_nn::VarBuilder;
use rayon::{ThreadPool, ThreadPoolBuilder};
use tokenizers::{Tokenizer, TruncationParams};

use yw_app::ports::{EmbedError, Embedder, ModelId, TextRole, Vector};

use crate::digests::expected_files;
use crate::error::{LoadError, RunError};
use crate::files::{
    CONFIG_FILE, TOKENIZER_FILE, WEIGHTS_FILE, digest_in, model_version, read_files,
};
use crate::models::{BuildError, Model, Models, Network};

/// The most tokens of a text a model reads: the positions it was trained with.
const MOST_TOKENS: usize = 512;

/// How many texts are embedded in one pass of the model.
const BATCH: usize = 32;

/// A model loaded from its files and run on the CPU.
pub struct CandleEmbedder {
    model: ModelId,
    known: &'static Model,
    loaded: Arc<Loaded>,
}

/// What a pass of the model needs; shared with the blocking threads the passes run on.
struct Loaded {
    network: Box<dyn Network>,
    tokenizer: Tokenizer,
    threads: ThreadPool,
}

impl CandleEmbedder {
    /// The one of `models` whose files are in `dir`, running its work on `threads` threads. It reads
    /// and checks all of them, 130 MB and more, so it is called once and off the async runtime.
    ///
    /// # Errors
    /// [`LoadError::Digests`] when the list of expected digests built in is not valid;
    /// [`LoadError::Files`] naming every file that is missing, unreadable or not the expected one;
    /// [`LoadError::Invalid`] when an expected file cannot be loaded; [`LoadError::Threads`] when
    /// the thread pool cannot be started.
    pub fn load(models: Models, dir: &Path, threads: NonZeroUsize) -> Result<Self, LoadError> {
        let known = standing_in(dir, models)?;
        let files = expected_files(known.digests).map_err(LoadError::Digests)?;
        let bytes = read_files(dir, files)?;
        let model = ModelId::new(known.name, &model_version(&files)).map_err(LoadError::Model)?;
        let invalid_tokenizer = |source| LoadError::Invalid {
            file: TOKENIZER_FILE,
            source,
        };
        let mut tokenizer = Tokenizer::from_bytes(&bytes.tokenizer).map_err(invalid_tokenizer)?;
        tokenizer.with_padding(Some(known.padding.into()));
        tokenizer
            .with_truncation(Some(TruncationParams {
                max_length: MOST_TOKENS,
                ..TruncationParams::default()
            }))
            .map_err(invalid_tokenizer)?;
        let invalid_weights = |error: candle_core::Error| LoadError::Invalid {
            file: WEIGHTS_FILE,
            source: Box::new(error),
        };
        let weights =
            VarBuilder::from_buffered_safetensors(bytes.weights, DType::F32, &Device::Cpu)
                .map_err(invalid_weights)?;
        let network = (known.build)(&bytes.config, weights).map_err(|error| match error {
            BuildError::Config(error) => LoadError::Invalid {
                file: CONFIG_FILE,
                source: Box::new(error),
            },
            BuildError::Weights(error) => invalid_weights(error),
        })?;
        let threads = ThreadPoolBuilder::new()
            .num_threads(threads.get())
            .thread_name(|index| format!("yw-embed-{index}"))
            .build()
            .map_err(LoadError::Threads)?;
        Ok(Self {
            model,
            known,
            loaded: Arc::new(Loaded {
                network,
                tokenizer,
                threads,
            }),
        })
    }

    /// The least cosine at which a text answers a phrase, by this model.
    pub const fn least_cosine(&self) -> f64 {
        self.known.least_cosine
    }

    /// What goes before a text of this role.
    const fn prefix(&self, role: TextRole) -> &'static str {
        match role {
            TextRole::Query => self.known.query_prefix,
            TextRole::Document => "",
        }
    }
}

/// The one of `models` whose configuration stands in `dir`; the usual one when it is none of theirs.
fn standing_in(dir: &Path, models: Models) -> Result<&'static Model, LoadError> {
    let found = digest_in(dir, CONFIG_FILE);
    for model in models.all() {
        let [config, ..] = expected_files(model.digests).map_err(LoadError::Digests)?;
        if found.as_deref() == Some(config.sha256) {
            return Ok(model);
        }
    }
    Ok(models.usual)
}

impl Loaded {
    /// The vectors of `texts`, on the model's own threads.
    fn embed(&self, texts: Vec<String>) -> Result<Vec<Vector>, RunError> {
        self.threads.install(|| self.pass(texts))
    }

    /// One pass of the model over `texts`: the output for each text's first token, scaled to
    /// length one.
    fn pass(&self, texts: Vec<String>) -> Result<Vec<Vector>, RunError> {
        let count = texts.len();
        let encodings = self
            .tokenizer
            .encode_batch(texts, true)
            .map_err(RunError::Tokenize)?;
        let length = encodings.first().map_or(0, |encoding| encoding.len());
        let mut ids = Vec::with_capacity(count * length);
        let mut mask = Vec::with_capacity(count * length);
        for encoding in &encodings {
            ids.extend_from_slice(encoding.get_ids());
            mask.extend_from_slice(encoding.get_attention_mask());
        }
        let ids = Tensor::from_vec(ids, (count, length), &Device::Cpu)?;
        let mask = Tensor::from_vec(mask, (count, length), &Device::Cpu)?;
        let output = self.network.forward(&ids, &mask)?;
        let first = output.i((.., 0))?;
        let length_one = first.broadcast_div(&first.sqr()?.sum_keepdim(D::Minus1)?.sqrt()?)?;
        length_one
            .to_vec2::<f32>()?
            .into_iter()
            .map(|values| Vector::new(values).map_err(RunError::Vector))
            .collect()
    }
}

#[async_trait]
impl Embedder for CandleEmbedder {
    fn model(&self) -> ModelId {
        self.model.clone()
    }

    async fn embed(&self, texts: &[String], role: TextRole) -> Result<Vec<Vector>, EmbedError> {
        let mut vectors = Vec::with_capacity(texts.len());
        for batch in texts.chunks(BATCH) {
            let inputs: Vec<String> = batch
                .iter()
                .map(|text| format!("{}{text}", self.prefix(role)))
                .collect();
            let loaded = self.loaded.clone();
            let made = tokio::task::spawn_blocking(move || loaded.embed(inputs))
                .await
                .map_err(RunError::Thread)
                .and_then(|made| made)
                .map_err(|error| EmbedError::Failed(Box::new(error)))?;
            vectors.extend(made);
        }
        Ok(vectors)
    }
}
