//! The stand-in for the erasing of projects.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::ProjectId;

use crate::ports::{Erased, ProjectErasing, StoreResult};

/// Answers each part of a project's erasing as the test scripted it, and that the project is gone once
/// the script has no more. It keeps what it was asked for, and erases nothing.
#[derive(Debug, Default)]
pub struct ScriptedErasing {
    scripts: Mutex<BTreeMap<ProjectId, VecDeque<StoreResult<Erased>>>>,
    asked: Mutex<Vec<(ProjectId, OffsetDateTime)>>,
}

impl ScriptedErasing {
    /// Answers the next parts of `project` with these, in order.
    pub fn answer(&self, project: ProjectId, parts: impl IntoIterator<Item = StoreResult<Erased>>) {
        let mut scripts = self.scripts.lock().unwrap_or_else(PoisonError::into_inner);
        scripts.entry(project).or_default().extend(parts);
    }

    /// The parts asked for: whose, and at what time.
    pub fn asked(&self) -> Vec<(ProjectId, OffsetDateTime)> {
        let asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.clone()
    }
}

#[async_trait]
impl ProjectErasing for ScriptedErasing {
    async fn erase_some(&self, project: ProjectId, now: OffsetDateTime) -> StoreResult<Erased> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.push((project, now));
        let mut scripts = self.scripts.lock().unwrap_or_else(PoisonError::into_inner);
        let next = scripts.get_mut(&project).and_then(VecDeque::pop_front);
        next.unwrap_or(Ok(Erased::Done))
    }
}
