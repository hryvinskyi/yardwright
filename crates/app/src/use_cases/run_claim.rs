//! Managed worktree claim identity and edit attribution.

use time::OffsetDateTime;

use yw_domain::claim::Claim;
use yw_domain::ids::{ItemId, MemberId};
use yw_domain::message::SessionLabel;
use yw_domain::run::{OpenRun, RunKey};
use yw_domain::worktree::{Holder, Silence};

use crate::error::AppError;
use crate::records::SessionRecord;
use crate::work::Work;

/// The runs of `member` that are not over, the one started last first.
pub(crate) async fn open_runs(work: &mut Work, member: MemberId) -> Result<Vec<OpenRun>, AppError> {
    let project = work.project_id();
    let mut claims = work.claims(project).await?;
    claims.retain(|claim| claim.member == member);
    let runs = work.open_runs_of(project, member).await?;
    let open = |run| {
        let mut open = OpenRun { run, claim: None };
        let its_own = claims.iter().find(|claim| open.works_on(claim.item));
        open.claim = its_own.cloned();
        open
    };
    Ok(runs.into_iter().map(open).collect())
}

/// The run a session was opened for, which its label names after the machine.
pub(super) fn session_run(session: &SessionRecord) -> Option<RunKey> {
    let (host, key) = session.label.as_str().rsplit_once('/')?;
    let run = RunKey::parse(key).ok().filter(RunKey::is_made)?;
    let of_this_host = session
        .host
        .as_str()
        .chars()
        .take(SessionLabel::MAX_CHARS - run.as_str().len() - 1)
        .eq(host.chars());
    of_this_host.then_some(run)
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

/// Checks that `session` is the run's own and that the run works for the item in a tree of a pool,
/// as a run that owns its claim does.
///
/// # Errors
/// [`AppError::RunSessionMismatch`]; [`AppError::RunWorktreeRequired`] without a live hold of a tree
/// for the item; [`AppError::Store`].
pub(super) async fn works_in_pool(
    work: &mut Work,
    session: &SessionRecord,
    run: &str,
    item: ItemId,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    is_session_of(session, run)?;
    if holds_item(work, session, item, now).await? {
        Ok(())
    } else {
        Err(AppError::RunWorktreeRequired)
    }
}

/// Checks that the label of `session` names the run.
///
/// # Errors
/// [`AppError::RunSessionMismatch`].
pub(super) fn is_session_of(session: &SessionRecord, run: &str) -> Result<(), AppError> {
    if session_run(session).is_some_and(|own| own.as_str() == run) {
        Ok(())
    } else {
        Err(AppError::RunSessionMismatch)
    }
}

/// Whether the run owns a claim on another item than `item`: a run owns one at most.
pub(super) fn owns_another(
    claims: &[Claim],
    session: &SessionRecord,
    run: &str,
    item: ItemId,
) -> bool {
    claims.iter().any(|claim| {
        claim.item != item
            && claim.member == session.member
            && claim.session == session.id
            && claim.run.as_deref() == Some(run)
    })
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
                && claim.run.as_deref() == Some(run.as_str())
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

#[cfg(test)]
mod tests {
    use yw_domain::session::{AgentLabel, HostName};

    use super::*;
    use crate::use_cases::testing::Env;
    use crate::use_cases::{RegisterSession, RegisterSessionInput};

    #[tokio::test]
    async fn a_session_is_of_the_run_its_label_names_after_its_machine_and_of_none_otherwise() {
        let env = Env::new().await;
        let long = format!("desktop/{}", "ї".repeat(SessionLabel::MAX_CHARS - 8));
        for (label, run) in [
            ("desktop/r-0123456789ab", Some("r-0123456789ab")),
            ("laptop/r-0123456789ab", None),
            ("desktop/mcp", None),
            (&long, None),
        ] {
            let input = RegisterSessionInput {
                host: HostName::parse("desktop").unwrap(),
                label: SessionLabel::parse(label).unwrap(),
                agent: AgentLabel::parse("agent").unwrap(),
                push: false,
            };
            let register = RegisterSession::new(&env.deps);
            let session = register.execute(&env.bob.actor, input).await.unwrap();
            let named = session_run(&session).map(|run| run.to_string());
            assert_eq!(named.as_deref(), run, "{label}");
        }
    }
}
