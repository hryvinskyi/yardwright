//! Which definitions of a published snapshot mean something close to a question.
//!
//! A likeness leads to definitions and says nothing of how they are related.

use std::future::poll_fn;
use std::ops::ControlFlow;
use std::pin::pin;
use std::task::Poll;

use time::Duration;

use yw_app::ports::{Embedder, Pacer, TextRole, Vector};
use yw_app::ranking::{Close, fuse};
use yw_code_engine::{EngineError, MOST_LIKELY, Question, Scope};
use yw_code_model::answer::{FoundBy, Meaning};
use yw_code_model::digest::Digest;
use yw_code_model::gaps::StopReason;
use yw_code_model::names::RelativePath;
use yw_code_model::publication::{DeclarationVectors, SnapshotRef};
use yw_code_model::reader::{Budget, SymbolId};

use crate::continuing::Begun;
use crate::dependencies::Dependencies;
use crate::error::CodeError;

/// How long the model may take over a question.
const MODEL_TIME: Duration = Duration::seconds(1);

/// What there is of a question to compare definitions with.
pub(crate) enum Probe {
    /// The server has no model.
    Off,
    /// The question was not given to the model, or the model gave nothing for it in time.
    Nothing,
    /// What the model made of the question.
    Made(Made),
}

/// The vector of a question.
pub(crate) struct Made {
    /// The model by its name and version.
    pub model: String,
    pub vector: Vector,
}

/// The definitions of a snapshot that mean something close to a question.
struct Compared {
    /// The closest first.
    close: Vec<SymbolId>,
    /// How many definitions have no vector because the snapshot has too many.
    left_out: u64,
    /// What a next part of the answer is held to.
    mark: Digest,
}

/// What likeness leads to when a question names nothing.
pub(crate) struct Likeness {
    /// The definitions of both lists in one order; none when only the words were looked at.
    pub joined: Option<Vec<(SymbolId, FoundBy)>>,
    /// Whether meaning was asked.
    pub state: Meaning,
    /// How many definitions were not compared because the snapshot has too many.
    pub left_out: u64,
    /// The mark of the model whose vectors were compared.
    pub mark: Option<Digest>,
}

/// The snapshot that answers, with what the caller may read of it and how long they wait.
pub(crate) struct Compares<'a> {
    pub vectors: &'a dyn DeclarationVectors,
    pub snapshot: &'a SnapshotRef,
    pub scope: &'a Scope,
    pub budget: &'a dyn Budget,
}

impl Probe {
    /// Gives a question to the model, unless something in it can only be a name or the answer began
    /// without meaning.
    pub async fn of(deps: &Dependencies, question: &str, begun: Begun) -> Self {
        let Some(embedder) = deps.meaning.embedder() else {
            return Self::Off;
        };
        let has_words_only = Question::parse(question).is_ok_and(|asked| asked.is_in_words());
        if !has_words_only || begun == Begun::ByWords {
            return Self::Nothing;
        }
        let vector = vector_of(&**embedder, &*deps.pacer, question).await;
        vector.map_or(Self::Nothing, |vector| {
            Self::Made(Made {
                model: embedder.model().to_string(),
                vector,
            })
        })
    }
}

/// The vector of a question; none when the model fails or takes too long.
async fn vector_of(embedder: &dyn Embedder, pacer: &dyn Pacer, question: &str) -> Option<Vector> {
    let texts = [question.to_owned()];
    let mut made = pin!(embedder.embed(&texts, TextRole::Query));
    let mut is_over = pin!(pacer.wait(MODEL_TIME));
    let made = poll_fn(|context| {
        if let Poll::Ready(made) = made.as_mut().poll(context) {
            return Poll::Ready(made.ok());
        }
        is_over.as_mut().poll(context).map(|()| None)
    });
    made.await?.into_iter().next()
}

impl Made {
    /// What tells this model from every other one in a continuation.
    fn mark(&self) -> Digest {
        Digest::of(self.model.as_bytes())
    }
}

impl Compares<'_> {
    /// What likeness leads to for a question whose words lead to `words`, the best first. An answer
    /// that began with meaning goes on with it or not at all.
    ///
    /// # Errors
    /// [`CodeError::ViewExpired`] when an answer that began with meaning cannot go on with it any
    /// more, and [`EngineError::Stopped`] when it cannot for now.
    pub fn likeness(
        &self,
        words: &[SymbolId],
        probe: &Probe,
        begun: Begun,
    ) -> Result<Likeness, CodeError> {
        let compared = match (begun, probe) {
            (Begun::ByWords, _) | (Begun::Here, Probe::Off | Probe::Nothing) => None,
            (Begun::Here, Probe::Made(made)) => match self.closest(made) {
                Err(CodeError::Engine(EngineError::Stopped(_))) => None,
                compared => compared?,
            },
            (Begun::ByMeaning(_), Probe::Off) => return Err(CodeError::ViewExpired),
            (Begun::ByMeaning(_), Probe::Nothing) => {
                return Err(EngineError::Stopped(StopReason::Time).into());
            }
            (Begun::ByMeaning(mark), Probe::Made(made)) => {
                if made.mark() != mark {
                    return Err(CodeError::ViewExpired);
                }
                Some(self.closest(made)?.ok_or(CodeError::ViewExpired)?)
            }
        };
        let Some(compared) = compared else {
            return Ok(Likeness {
                joined: None,
                state: match probe {
                    Probe::Off => Meaning::Off,
                    Probe::Nothing | Probe::Made(_) => Meaning::NotReady,
                },
                left_out: 0,
                mark: None,
            });
        };
        let joined = fuse(&[words, compared.close.as_slice()]).into_iter();
        let joined = joined.take(MOST_LIKELY).map(|(definition, _)| {
            let found_by = if words.contains(&definition) {
                FoundBy::Words
            } else {
                FoundBy::Meaning
            };
            (definition, found_by)
        });
        // How large a part is that the caller may not read is not for them to know.
        let reads_all = self.scope.holds_all_of(&self.snapshot.shelf.repository);
        Ok(Likeness {
            joined: Some(joined.collect()),
            state: Meaning::Used,
            left_out: if reads_all { compared.left_out } else { 0 },
            mark: Some(compared.mark),
        })
    }

    /// The definitions that the caller may read and whose vectors lie close to that of the
    /// question; none when the snapshot has no finished set of the model.
    ///
    /// # Errors
    /// [`EngineError::Stopped`] when the time ran out before all of them were compared.
    fn closest(&self, made: &Made) -> Result<Option<Compared>, CodeError> {
        let repository = &self.snapshot.shelf.repository;
        let mut close = Close::to(&made.vector);
        let mut stopped = None;
        let mut compare = |definition: SymbolId, path: &RelativePath, numbers: &[f32]| {
            stopped = self.budget.stop();
            if stopped.is_some() {
                return ControlFlow::Break(());
            }
            if self.scope.holds(repository, path) {
                close.compare(definition, numbers);
            }
            ControlFlow::Continue(())
        };
        let vectors = self.vectors;
        let set = vectors.visit(self.snapshot, &made.model, &mut compare)?;
        if let Some(reason) = stopped {
            return Err(EngineError::Stopped(reason).into());
        }
        Ok(set.map(|set| Compared {
            close: close.ranked(),
            left_out: set.left_out,
            mark: made.mark(),
        }))
    }
}
