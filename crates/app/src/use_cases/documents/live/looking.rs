//! What whoever serves the open documents asks again from time to time.

use std::collections::{BTreeMap, BTreeSet};

use yw_domain::document::Document;
use yw_domain::handle::Handle;
use yw_domain::ids::{DocumentId, ProjectId};
use yw_domain::member::DisplayName;

use super::{LiveRefused, WriteLive, refused_all};
use crate::error::AppError;
use crate::records::LiveMark;
use crate::use_cases::SignedIn;

/// Somebody who writes live, as the others see them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LivePerson {
    /// Their handle.
    pub handle: Handle,
    /// The name they are shown by.
    pub name: DisplayName,
}

/// Where an open document stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveLook {
    /// The document.
    pub document: Document,
    /// Where its joint text stands.
    pub mark: LiveMark,
}

impl WriteLive {
    /// Who it is, when they may still write live in their project.
    ///
    /// # Errors
    /// [`AppError::Unauthorized`] when what they signed in with works no more; [`AppError::Document`] without a
    /// knowledge base; [`AppError::ProjectMoved`] or [`AppError::ProjectEnds`] when the project takes no changes;
    /// [`AppError::Store`] when the store fails.
    pub async fn who(&self, by: &SignedIn) -> Result<LivePerson, AppError> {
        let mut work = self.desk.look_unattended(by.actor.project).await?;
        if !by.is_still(&mut work, self.desk.now()).await? {
            return Err(AppError::Unauthorized);
        }
        let member = work.member(by.actor.project, by.actor.member).await?;
        let member = member.ok_or(AppError::Unauthorized)?;
        Ok(LivePerson {
            handle: member.handle,
            name: member.display_name,
        })
    }

    /// Where each of these open documents stands, or why nothing can be written into it any more.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub async fn look(
        &self,
        project: ProjectId,
        documents: &BTreeSet<DocumentId>,
    ) -> Result<BTreeMap<DocumentId, Result<LiveLook, LiveRefused>>, AppError> {
        let mut work = match self.desk.look_unattended(project).await {
            Ok(work) => work,
            Err(error) => {
                let refused = refused_all(error)?;
                return Ok(documents.iter().map(|id| (*id, Err(refused))).collect());
            }
        };
        let mut looks = BTreeMap::new();
        for id in documents {
            let document = work.document(project, *id).await?;
            let look = match document.filter(|document| document.removed_at.is_none()) {
                None => Err(LiveRefused::Removed),
                Some(document) => match work.live_mark(project, *id).await? {
                    None => Err(LiveRefused::BegunAnew),
                    Some(mark) => Ok(LiveLook { document, mark }),
                },
            };
            looks.insert(*id, look);
        }
        Ok(looks)
    }
}
