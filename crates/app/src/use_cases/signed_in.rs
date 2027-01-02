//! Somebody who stays signed in for longer than one request.

use time::OffsetDateTime;

use crate::actor::Actor;
use crate::error::AppError;
use crate::token::TokenHash;
use crate::use_cases::authenticate::{is_in_use, is_there};
use crate::use_cases::resolve_ui_session::session_signs_in;
use crate::work::Work;

/// Who it is, and what they signed in with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedIn {
    /// Who they were when they came.
    pub actor: Actor,
    /// The browser session they came in. Its end is theirs too, though the token goes on working.
    pub session: Option<TokenHash>,
}

impl SignedIn {
    /// Whether what they signed in with still works at `now`, in the project that `work` is about, and they are
    /// a person there.
    pub(crate) async fn is_still(
        &self,
        work: &mut Work,
        now: OffsetDateTime,
    ) -> Result<bool, AppError> {
        let project = work.project_id();
        let id = self.actor.member;
        if !is_there(&mut **work, project, now).await?
            || !is_in_use(work, id, &self.actor.token).await?
        {
            return Ok(false);
        }
        let member = work.member(project, id).await?;
        if !member.is_some_and(|member| member.is_present() && member.role.is_person()) {
            return Ok(false);
        }
        match &self.session {
            None => Ok(true),
            Some(session) => session_signs_in(work, session, &self.actor, now).await,
        }
    }
}
