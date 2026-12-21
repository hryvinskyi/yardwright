//! Managed worktree claim identity and edit attribution.

use time::OffsetDateTime;
use yw_domain::claim::Claim;
use yw_domain::ids::ItemId;
use yw_domain::message::SessionLabel;
use yw_domain::worktree::{Holder, Silence};

use crate::error::AppError;
use crate::records::SessionRecord;
use crate::work::Work;

pub(super) fn session_run(session: &SessionRecord) -> Option<&str> {
    let (host, key) = session.label.as_str().rsplit_once('/')?;
    let suffix = key.strip_prefix("r-")?;
    (suffix.len() == 12
        && suffix
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        && session
            .host
            .as_str()
            .chars()
            .take(SessionLabel::MAX_CHARS - key.len() - 1)
            .eq(host.chars()))
    .then_some(key)
}

pub(super) async fn holds_item(
    work: &mut Work,
    session: &SessionRecord,
    item: ItemId,
    now: OffsetDateTime,
) -> Result<bool, AppError> {
    if !session.is_open() {
        return Ok(false);
    }
    let project = work.project_id();
    let pools = work.worktree_pools(project).await?;
    Ok(pools.iter().any(|pool| {
        pool.key().member == session.member
            && pool.holds().iter().any(|hold| {
                hold.holder == Holder::Session(session.id)
                    && hold.item.id() == Some(item)
                    && !hold.is_silent(now, Silence::DEFAULT)
            })
    }))
}

pub(super) async fn edit_claims(
    work: &mut Work,
    session: &SessionRecord,
    now: OffsetDateTime,
) -> Result<Vec<Claim>, AppError> {
    let project = work.project_id();
    let mut claims = work.claims(project).await?;
    if let Some(run) = session_run(session) {
        let owned = claims.iter().find(|claim| {
            claim.member == session.member
                && claim.session == session.id
                && claim.run.as_deref() == Some(run)
        });
        let item = match owned {
            Some(claim) if holds_item(work, session, claim.item, now).await? => Some(claim.item),
            _ => None,
        };
        claims.retain(|claim| claim.member != session.member || Some(claim.item) == item);
    } else {
        claims.retain(|claim| claim.member != session.member || claim.run.is_none());
    }
    Ok(claims)
}
