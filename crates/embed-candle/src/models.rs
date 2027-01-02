//! The models that are known here, and what each needs beside its files.

use candle_core::Tensor;
use candle_nn::VarBuilder;
use candle_transformers::models::{bert, xlm_roberta};
use tokenizers::PaddingParams;

/// A model that is known here. Its files say which one it is: see [`Models`].
#[derive(Debug)]
pub struct Model {
    /// As the vectors it makes record it.
    pub(crate) name: &'static str,
    /// The list of its files and their SHA-256, one `<digest>  <file>` line each, in the form `sha256sum -c`
    /// reads, as the repository's deploy files hold it.
    pub(crate) digests: &'static str,
    /// What its authors prescribe to put before a phrase searched with, so that it lies close to the passages
    /// that answer it rather than to phrases like it.
    pub(crate) query_prefix: &'static str,
    /// What fills the shorter texts of a batch.
    pub(crate) padding: Padding,
    /// Builds the network from the text of `config.json` and the weights.
    pub(crate) build: Build,
}

/// The models that may stand in a directory.
#[derive(Debug, Clone, Copy)]
pub struct Models {
    /// The one whose files are missed when the directory holds none that is known.
    pub(crate) usual: &'static Model,
    pub(crate) others: &'static [&'static Model],
}

/// The sign that fills a batch.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Padding {
    token: &'static str,
    id: u32,
}

type Build = fn(&[u8], VarBuilder<'_>) -> Result<Box<dyn Network>, BuildError>;

/// Why a network could not be built of files that are the right ones.
pub(crate) enum BuildError {
    Config(serde_json::Error),
    Weights(candle_core::Error),
}

/// What makes an output for each token of a batch of texts.
pub(crate) trait Network: Send + Sync {
    /// The output for `ids`, one row for each text, of which `mask` says with 1 what is no filling.
    fn forward(&self, ids: &Tensor, mask: &Tensor) -> candle_core::Result<Tensor>;
}

/// Matches the items of a project, and the definitions of its code, in English.
pub const FOR_ITEMS: Models = Models {
    usual: &Model {
        name: "bge-small-en-v1.5",
        digests: include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../deploy/embed-model.sha256"
        )),
        query_prefix: "Represent this sentence for searching relevant passages: ",
        padding: Padding {
            token: "[PAD]",
            id: 0,
        },
        build: bert,
    },
    others: &[],
};

/// Finds notes, also by a question in another language than theirs. The smaller one takes a sixth of the work
/// and finds less.
pub const FOR_NOTES: Models = Models {
    usual: &Model {
        name: "granite-embedding-278m-multilingual",
        digests: include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../deploy/embed-model-granite-278m.sha256"
        )),
        ..GRANITE
    },
    others: &[&Model {
        name: "granite-embedding-107m-multilingual",
        digests: include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../deploy/embed-model-granite-107m.sha256"
        )),
        ..GRANITE
    }],
};

/// The least cosine at which, by one of [`FOR_NOTES`], a section answers a question.
pub const NOTE_ANSWERS_FROM: f64 = 0.55;

/// The least cosine at which, by one of them, a section says something close to what another note says on the
/// whole. Sections of notes about one product lie at 0.74 from each other when they have nothing in common but
/// that, and 19 of 20 such pairs below 0.81.
pub const NOTE_IS_CLOSE_FROM: f64 = 0.82;

/// What the two models of this family have in common.
const GRANITE: Model = Model {
    name: "",
    digests: "",
    query_prefix: "",
    padding: Padding {
        token: "<pad>",
        id: 1,
    },
    build: xlm_roberta,
};

impl Models {
    pub(crate) fn all(self) -> impl Iterator<Item = &'static Model> {
        std::iter::once(self.usual).chain(self.others.iter().copied())
    }
}

impl From<Padding> for PaddingParams {
    fn from(padding: Padding) -> Self {
        Self {
            pad_id: padding.id,
            pad_token: padding.token.to_owned(),
            ..Self::default()
        }
    }
}

fn bert(config: &[u8], weights: VarBuilder<'_>) -> Result<Box<dyn Network>, BuildError> {
    let config: bert::Config = serde_json::from_slice(config).map_err(BuildError::Config)?;
    let model = bert::BertModel::load(weights, &config).map_err(BuildError::Weights)?;
    Ok(Box::new(model))
}

impl Network for bert::BertModel {
    fn forward(&self, ids: &Tensor, mask: &Tensor) -> candle_core::Result<Tensor> {
        Self::forward(self, ids, &ids.zeros_like()?, Some(mask))
    }
}

fn xlm_roberta(config: &[u8], weights: VarBuilder<'_>) -> Result<Box<dyn Network>, BuildError> {
    let config: xlm_roberta::Config = serde_json::from_slice(config).map_err(BuildError::Config)?;
    let model = xlm_roberta::XLMRobertaModel::new(&config, weights).map_err(BuildError::Weights)?;
    Ok(Box::new(model))
}

impl Network for xlm_roberta::XLMRobertaModel {
    fn forward(&self, ids: &Tensor, mask: &Tensor) -> candle_core::Result<Tensor> {
        Self::forward(self, ids, mask, &ids.zeros_like()?, None, None, None)
    }
}
