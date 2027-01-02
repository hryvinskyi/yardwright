use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::Semaphore;

use yw_app::fakes::KeywordEmbedder;
use yw_app::ports::{EmbedError, Embedder, ModelId, TextRole, Vector};
use yw_knowledge::{Cosines, Meanings};

use super::NotesModel;

/// A model that is done with a call once it is let go on.
struct Held {
    model: KeywordEmbedder,
    may_go_on: Semaphore,
    begun: AtomicUsize,
}

#[async_trait]
impl Embedder for Held {
    fn model(&self) -> ModelId {
        self.model.model()
    }

    async fn embed(&self, texts: &[String], role: TextRole) -> Result<Vec<Vector>, EmbedError> {
        self.begun.fetch_add(1, Ordering::Relaxed);
        self.may_go_on.acquire().await.unwrap().forget();
        self.model.embed(texts, role).await
    }
}

#[tokio::test]
async fn a_question_that_takes_too_long_is_given_up_and_holds_the_model_until_it_is_done() {
    let id = ModelId::new("tiny-model", "1").unwrap();
    let held = Arc::new(Held {
        model: KeywordEmbedder::new(id, &[&["apple"]]),
        may_go_on: Semaphore::new(0),
        begun: AtomicUsize::new(0),
    });
    let cosines = Cosines {
        answers: 0.5,
        close: 0.5,
    };
    let model = NotesModel {
        patience: Duration::from_millis(50),
        ..NotesModel::loaded(held.clone(), cosines)
    };
    assert_eq!(model.of_question("apple").await.unwrap(), None);
    assert_eq!(model.of_question("apple").await.unwrap(), None);
    assert_eq!(held.begun.load(Ordering::Relaxed), 1);

    held.may_go_on.add_permits(2);
    let made = model.of_openings(&["apple".to_owned()]).await.unwrap();
    assert_eq!(made.len(), 1);
    assert_eq!(held.begun.load(Ordering::Relaxed), 2);
}
