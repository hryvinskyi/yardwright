//! The model by which notes are found, loaded once it is needed.

use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::Mutex;
use tokio::task::spawn_blocking;
use tokio::time::{Instant, timeout_at};

use yw_app::ports::{EmbedError, Embedder, TextRole, Vector};
use yw_knowledge::{Cosines, Meanings, Model, Standing};

use crate::config::EmbedConfig;
#[cfg(feature = "embed")]
use crate::meaning::threads;

#[cfg(test)]
mod patience_tests;

/// How long somebody who searches waits for the meaning of the question.
const PATIENCE: Duration = Duration::from_secs(2);

/// The model by which notes are found. It does one thing at a time, in the order in which it was asked: two at
/// once would share its threads, and both be late.
pub struct NotesModel {
    state: RwLock<State>,
    turn: Arc<Mutex<()>>,
    patience: Duration,
}

#[derive(Clone)]
enum State {
    Off,
    NotYet(EmbedConfig),
    Failed,
    On(Loaded),
}

#[derive(Clone)]
struct Loaded {
    embedder: Arc<dyn Embedder>,
    cosines: Cosines,
}

impl NotesModel {
    /// The model whose files stand in the directory that is named. They are read when it is needed first.
    pub fn of(config: Option<EmbedConfig>) -> Self {
        Self::standing_at(config.map_or(State::Off, State::NotYet))
    }

    /// A model that is loaded, and from which cosine on two texts belong together by it.
    pub fn loaded(embedder: Arc<dyn Embedder>, cosines: Cosines) -> Self {
        Self::standing_at(State::On(Loaded { embedder, cosines }))
    }

    fn standing_at(state: State) -> Self {
        Self {
            state: RwLock::new(state),
            turn: Arc::default(),
            patience: PATIENCE,
        }
    }

    fn state(&self) -> State {
        let state = self.state.read().unwrap_or_else(PoisonError::into_inner);
        state.clone()
    }

    fn embedder(&self) -> Result<Arc<dyn Embedder>, EmbedError> {
        match self.state() {
            State::On(loaded) => Ok(loaded.embedder),
            State::Off | State::NotYet(_) | State::Failed => {
                Err(EmbedError::Failed("the model is not loaded".into()))
            }
        }
    }
}

#[async_trait]
impl Meanings for NotesModel {
    fn standing(&self) -> Standing {
        match self.state() {
            State::Off => Standing::Off,
            State::NotYet(_) => Standing::NotYet,
            State::Failed => Standing::Failed,
            State::On(loaded) => Standing::On(Model {
                id: loaded.embedder.model().to_string(),
                cosines: loaded.cosines,
            }),
        }
    }

    async fn load(&self) {
        let State::NotYet(config) = self.state() else {
            return;
        };
        let loaded = spawn_blocking(move || load(&config)).await;
        let loaded = loaded.unwrap_or_else(|error| {
            tracing::error!(error = %error, "loading the model for notes ended abnormally");
            None
        });
        let mut state = self.state.write().unwrap_or_else(PoisonError::into_inner);
        *state = loaded.map_or(State::Failed, State::On);
    }

    async fn of_question(&self, question: &str) -> Result<Option<Vector>, EmbedError> {
        let embedder = self.embedder()?;
        let until = Instant::now() + self.patience;
        let Ok(turn) = timeout_at(until, self.turn.clone().lock_owned()).await else {
            return Ok(None);
        };
        let question = [question.to_owned()];
        // It keeps its turn until it is done, also when nobody waits for it any more.
        let work = tokio::spawn(async move {
            let _turn = turn;
            embedder.embed(&question, TextRole::Query).await
        });
        match timeout_at(until, work).await {
            Ok(Ok(made)) => Ok(made?.into_iter().next()),
            Ok(Err(ended)) => Err(EmbedError::Failed(ended.into())),
            Err(_) => Ok(None),
        }
    }

    async fn of_openings(&self, openings: &[String]) -> Result<Vec<Vector>, EmbedError> {
        let embedder = self.embedder()?;
        let _turn = self.turn.lock().await;
        embedder.embed(openings, TextRole::Document).await
    }
}

#[cfg(feature = "embed")]
fn load(config: &EmbedConfig) -> Option<Loaded> {
    use yw_embed_candle::{CandleEmbedder, FOR_NOTES, NOTE_ANSWERS_FROM, NOTE_IS_CLOSE_FROM};

    let threads = threads(config);
    match CandleEmbedder::load(FOR_NOTES, &config.dir, threads) {
        Ok(embedder) => {
            tracing::info!(model = %embedder.model(), threads = threads.get(), "notes are found by meaning");
            Some(Loaded {
                cosines: Cosines {
                    answers: NOTE_ANSWERS_FROM,
                    close: NOTE_IS_CLOSE_FROM,
                },
                embedder: Arc::new(embedder),
            })
        }
        Err(error) => {
            tracing::warn!(
                dir = %config.dir.display(),
                error = %error,
                cause = ?error,
                "notes are found by their words alone; the directory named by YW_KNOWLEDGE_MODEL_DIR cannot be used"
            );
            None
        }
    }
}

#[cfg(not(feature = "embed"))]
fn load(config: &EmbedConfig) -> Option<Loaded> {
    tracing::warn!(
        dir = %config.dir.display(),
        "notes are found by their words alone; this build of the server carries no embedding model"
    );
    None
}
