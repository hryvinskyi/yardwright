//! Joint texts that have grown far beyond what they say, as they hold everything that was ever deleted in them.

use std::sync::Arc;

use yw_domain::ids::{DocumentId, ProjectId};

use super::WriteLive;
use super::catching_up::{Behind, begun};
use crate::error::AppError;
use crate::use_cases::documents::desk::Desk;
use crate::use_cases::documents::finding::latest_text;

/// What a state that nobody has open may be longer than four times its text.
const SPARE: usize = 1024 * 1024;

/// The longest state that is kept though people have it open.
pub(super) const LONGEST_STATE: usize = 8 * 1024 * 1024;

impl WriteLive {
    /// Begins the joint text of a document anew once it is much longer than what it says. Nobody is to have the
    /// document open: whoever does has to open it again.
    ///
    /// # Errors
    /// As [`Self::open`].
    pub async fn renew(&self, project: ProjectId, document: DocumentId) -> Result<(), AppError> {
        self.desk.gather(project, document).await?;
        let longest = |text: usize| text.saturating_mul(4).saturating_add(SPARE);
        self.desk.renew(project, document, longest).await
    }
}

impl Desk {
    /// Begins the joint text anew when it is longer than `longest` says for a text of that many bytes, unless
    /// something waits in it that is in no version yet.
    pub(in crate::use_cases::documents) async fn renew(
        &self,
        project: ProjectId,
        id: DocumentId,
        longest: impl Fn(usize) -> usize,
    ) -> Result<(), AppError> {
        let mut work = self.look_unattended(project).await?;
        let Some(document) = work.document(project, id).await? else {
            return Ok(());
        };
        let Some(behind) = Behind::read(&mut work, document).await? else {
            return Ok(());
        };
        if behind.ahead.is_some() || work.last_live_edit(project, id).await?.is_some() {
            return Ok(());
        }
        let text = latest_text(&mut work, &behind.document).await?;
        drop(work);
        if behind.state.state.len() <= longest(text.len()) {
            return Ok(());
        }
        let joint = Arc::clone(&self.joint_texts);
        let through = behind.document.head;
        let begun = self.aside(move || begun(&text, through, &*joint));
        let begun = begun.await??;
        let mut work = self.begin_unattended(project).await?;
        if behind.is_still(&mut work).await? && work.last_live_edit(project, id).await?.is_none() {
            work.put_live_state(project, id, &begun).await?;
            work.commit_quietly().await?;
        }
        Ok(())
    }
}
