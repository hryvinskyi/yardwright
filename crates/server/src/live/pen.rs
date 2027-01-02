//! Stores what is written into the open documents, what came at the same time in one transaction for each project.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::oneshot;

use yw_app::AppError;
use yw_app::ports::StoreError;
use yw_app::use_cases::{LiveRefused, LiveWriting, UseCases};
use yw_domain::ids::ProjectId;

/// How long it waits while somebody else holds the database.
const PAUSE: Duration = Duration::from_millis(100);

/// What became of each thing that was to be stored.
pub(super) type Answers = Vec<Result<(), LiveRefused>>;

struct Job {
    project: ProjectId,
    writings: Vec<LiveWriting>,
    answer: oneshot::Sender<Answers>,
}

/// Where everything is stored that people write live.
pub(super) struct Pen {
    app: Arc<UseCases>,
    waiting: Mutex<Vec<Job>>,
    /// Whoever holds it stores all that waits, also what others brought.
    turn: tokio::sync::Mutex<()>,
}

impl Pen {
    pub(super) fn new(app: Arc<UseCases>) -> Self {
        Self {
            app,
            waiting: Mutex::default(),
            turn: tokio::sync::Mutex::new(()),
        }
    }

    /// Stores these, and says what became of each; `None` when the store failed. It waits for as long as others
    /// hold the database.
    pub(super) async fn store(
        &self,
        project: ProjectId,
        writings: Vec<LiveWriting>,
    ) -> Option<Answers> {
        let (answer, answered) = oneshot::channel();
        self.lock().push(Job {
            project,
            writings,
            answer,
        });
        let turn = self.turn.lock().await;
        let mut jobs: BTreeMap<ProjectId, Vec<Job>> = BTreeMap::new();
        for job in std::mem::take(&mut *self.lock()) {
            jobs.entry(job.project).or_default().push(job);
        }
        for (project, jobs) in jobs {
            self.store_all(project, jobs).await;
        }
        drop(turn);
        answered.await.ok()
    }

    async fn store_all(&self, project: ProjectId, jobs: Vec<Job>) {
        let writings: Vec<LiveWriting> = jobs
            .iter()
            .flat_map(|job| job.writings.iter().cloned())
            .collect();
        let mut answers = loop {
            match self.app.write_live.execute(project, writings.clone()).await {
                Ok(answers) => break answers.into_iter(),
                Err(AppError::Store(StoreError::Busy)) => tokio::time::sleep(PAUSE).await,
                Err(error) => {
                    tracing::error!(%project, code = error.code(), error = ?error, "what was written live could not be stored");
                    return;
                }
            }
        };
        for job in jobs {
            let theirs = answers.by_ref().take(job.writings.len()).collect();
            // A room that is gone asks for no answer.
            drop(job.answer.send(theirs));
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Job>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
