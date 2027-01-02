//! Candidates put before those who may approve them.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;
use time::OffsetDateTime;

use yw_app::ports::{OpenProposal, ProposalRows, ProposalsListed, PublicationEnd, StoreResult};
use yw_domain::ids::{MemberId, ProjectId, ProposalId, ThreadId};
use yw_domain::proposal::{
    Approval, ApprovalSought, CandidateDigest, CandidateStart, Closing, Hand, HandHeld, Proposal,
    ProposalEnd, ProposalState, ProposalWords, WhatItIsCalled,
};
use yw_domain::recipient::RecipientName;
use yw_domain::session::HostName;

use super::Statement;
use crate::SqliteTx;
use crate::codec::{Fields, int, json, nanos, opt_nanos};

/// What the rows are read from, as a fault of one names it.
const TABLE: &str = "candidate_proposals";

const WAITING: &str = "waiting";
const APPROVED: &str = "approved";
const PUBLISHING: &str = "publishing";
const DECLINED: &str = "declined";
const WITHDRAWN: &str = "withdrawn";
const PUBLISHED: &str = "published";
const FAILED: &str = "failed";

/// A query of whole proposals, as [`proposal`] reads them.
macro_rules! proposals_where {
    ($rest:literal) => {
        concat!(
            "SELECT id, proposed, made_by, made_at, thread_id, state, approved_by, approved_at, said, ",
            "asked_until, reference, closed_by, closed_at, ending, hand, hand_by, hand_host, hand_since, ",
            "hand_seen_at FROM candidate_proposals WHERE project_id = ?1 AND ",
            $rest
        )
    };
}

fn digest(row: &SqliteRow) -> StoreResult<CandidateDigest> {
    Fields::of(row, TABLE).parse("candidate", CandidateDigest::parse)
}

fn proposal(row: &SqliteRow) -> StoreResult<Proposal> {
    let f = Fields::of(row, TABLE);
    Ok(Proposal {
        id: ProposalId(f.number("id")?),
        proposed: f.json("proposed")?,
        by: MemberId(f.number("made_by")?),
        at: f.time("made_at")?,
        thread: f.opt_number("thread_id")?.map(ThreadId),
        state: state(&f)?,
        hand: hand(&f)?,
    })
}

fn approval(f: &Fields<'_>) -> StoreResult<Option<Approval>> {
    let by = f.opt_number("approved_by")?.map(MemberId);
    let approval = by.zip(f.opt_time("approved_at")?);
    Ok(approval.map(|(by, at)| Approval { by, at }))
}

fn open_in_brief(row: &SqliteRow) -> StoreResult<OpenProposal> {
    let f = Fields::of(row, TABLE);
    Ok(OpenProposal {
        id: ProposalId(f.number("id")?),
        candidate: f.parse("candidate", CandidateDigest::parse)?,
        recipient: f.parse("recipient", RecipientName::parse)?,
        sought: ApprovalSought {
            by: MemberId(f.number("made_by")?),
            at: f.time("made_at")?,
            approval: approval(&f)?,
            has_begun: f.text("state")? == PUBLISHING,
        },
    })
}

fn state(f: &Fields<'_>) -> StoreResult<ProposalState> {
    let approval = approval(f)?;
    let given = || approval.ok_or_else(|| f.bad("approved_by", "nobody approved it"));
    let said = f.opt_parse("said", ProposalWords::parse)?;
    let taken = f.opt_parse("reference", WhatItIsCalled::parse)?;
    match f.text("state")?.as_str() {
        WAITING => Ok(ProposalState::Waiting),
        APPROVED => Ok(ProposalState::Approved {
            approval: given()?,
            refused: said,
        }),
        PUBLISHING => Ok(ProposalState::Publishing {
            approval: given()?,
            asked_until: f.opt_time("asked_until")?,
            begun: said,
            taken,
        }),
        DECLINED | WITHDRAWN | PUBLISHED | FAILED => Ok(ProposalState::Closed(Closing {
            by: MemberId(f.number("closed_by")?),
            at: f.time("closed_at")?,
            approval,
            taken,
            end: f.json("ending")?,
        })),
        _ => Err(f.bad("state", "a state that no proposal has")),
    }
}

fn hand(f: &Fields<'_>) -> StoreResult<Option<HandHeld>> {
    let Some(hand) = f.opt_parse("hand", Hand::parse)? else {
        return Ok(None);
    };
    Ok(Some(HandHeld {
        hand,
        by: MemberId(f.number("hand_by")?),
        host: f.parse("hand_host", HostName::parse)?,
        since: f.time("hand_since")?,
        seen_at: f.time("hand_seen_at")?,
    }))
}

/// What the columns hold that change.
struct Standing<'a> {
    state: &'static str,
    said: Option<&'a ProposalWords>,
    asked_until: Option<OffsetDateTime>,
    reference: Option<&'a WhatItIsCalled>,
    closing: Option<&'a Closing>,
}

impl<'a> Standing<'a> {
    fn of(state: &'a ProposalState) -> Self {
        let bare = Self {
            state: WAITING,
            said: None,
            asked_until: None,
            reference: None,
            closing: None,
        };
        match state {
            ProposalState::Waiting => bare,
            ProposalState::Approved { refused, .. } => Self {
                state: APPROVED,
                said: refused.as_ref(),
                ..bare
            },
            ProposalState::Publishing {
                asked_until,
                begun,
                taken,
                ..
            } => Self {
                state: PUBLISHING,
                said: begun.as_ref(),
                asked_until: *asked_until,
                reference: taken.as_ref(),
                closing: None,
            },
            ProposalState::Closed(closing) => Self {
                state: match closing.end {
                    ProposalEnd::Declined { .. } => DECLINED,
                    ProposalEnd::Withdrawn { .. } => WITHDRAWN,
                    ProposalEnd::Published { .. } => PUBLISHED,
                    ProposalEnd::Failed { .. } => FAILED,
                },
                reference: closing.taken.as_ref(),
                closing: Some(closing),
                ..bare
            },
        }
    }
}

/// Binds the project, the number and the columns that change: ?1 to ?16.
fn bound<'q>(
    statement: Statement<'q>,
    project: ProjectId,
    proposal: &Proposal,
) -> StoreResult<Statement<'q>> {
    let id = |member: MemberId| int(member.get());
    let standing = Standing::of(&proposal.state);
    let approval = proposal.approval();
    let closing = standing.closing;
    let hand = proposal.hand.as_ref();
    Ok(statement
        .bind(int(project.get())?)
        .bind(int(proposal.id.get())?)
        .bind(standing.state)
        .bind(approval.map(|one| id(one.by)).transpose()?)
        .bind(opt_nanos(approval.map(|one| one.at))?)
        .bind(standing.said.map(|said| said.as_str().to_owned()))
        .bind(opt_nanos(standing.asked_until)?)
        .bind(standing.reference.map(|one| one.as_str().to_owned()))
        .bind(closing.map(|one| id(one.by)).transpose()?)
        .bind(opt_nanos(closing.map(|one| one.at))?)
        .bind(closing.map(|one| json(&one.end)).transpose()?)
        .bind(hand.map(|held| held.hand.as_str().to_owned()))
        .bind(hand.map(|held| id(held.by)).transpose()?)
        .bind(hand.map(|held| held.host.as_str().to_owned()))
        .bind(opt_nanos(hand.map(|held| held.since))?)
        .bind(opt_nanos(hand.map(|held| held.seen_at))?))
}

#[async_trait]
impl ProposalRows for SqliteTx {
    async fn insert_proposal(
        &mut self,
        project: ProjectId,
        proposal: &Proposal,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO candidate_proposals (project_id, id, state, approved_by, approved_at, said, \
             asked_until, reference, closed_by, closed_at, ending, hand, hand_by, hand_host, \
             hand_since, hand_seen_at, candidate, recipient, proposed, made_by, made_at, thread_id) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, \
             ?18, ?19, ?20, ?21, ?22)",
        );
        let thread = proposal.thread.map(|thread| int(thread.get()));
        let statement = bound(statement, project, proposal)?
            .bind(proposal.proposed.candidate.as_str().to_owned())
            .bind(proposal.proposed.recipient.as_str().to_owned())
            .bind(json(&proposal.proposed)?)
            .bind(int(proposal.by.get())?)
            .bind(nanos(proposal.at)?)
            .bind(thread.transpose()?);
        self.run(statement).await?;
        Ok(())
    }

    async fn update_proposal(
        &mut self,
        project: ProjectId,
        proposal: &Proposal,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "UPDATE candidate_proposals SET state = ?3, approved_by = ?4, approved_at = ?5, \
             said = ?6, asked_until = ?7, reference = ?8, closed_by = ?9, closed_at = ?10, \
             ending = ?11, hand = ?12, hand_by = ?13, hand_host = ?14, hand_since = ?15, \
             hand_seen_at = ?16 WHERE project_id = ?1 AND id = ?2",
        );
        self.run(bound(statement, project, proposal)?).await?;
        Ok(())
    }

    async fn proposal(
        &mut self,
        project: ProjectId,
        id: ProposalId,
    ) -> StoreResult<Option<Proposal>> {
        let statement = sqlx::query(proposals_where!("id = ?2"))
            .bind(int(project.get())?)
            .bind(int(id.get())?);
        let row = self.optional(statement).await?;
        row.as_ref().map(proposal).transpose()
    }

    async fn open_proposal_of(
        &mut self,
        project: ProjectId,
        candidate: &CandidateDigest,
    ) -> StoreResult<Option<Proposal>> {
        let statement = sqlx::query(proposals_where!("candidate = ?2 AND closed_at IS NULL"))
            .bind(int(project.get())?)
            .bind(candidate.as_str().to_owned());
        let row = self.optional(statement).await?;
        row.as_ref().map(proposal).transpose()
    }

    async fn latest_proposal_of(
        &mut self,
        project: ProjectId,
        candidate: &CandidateDigest,
    ) -> StoreResult<Option<Proposal>> {
        let statement = sqlx::query(proposals_where!(
            "candidate = ?2 ORDER BY closed_at IS NULL DESC, id DESC LIMIT 1"
        ))
        .bind(int(project.get())?)
        .bind(candidate.as_str().to_owned());
        let row = self.optional(statement).await?;
        row.as_ref().map(proposal).transpose()
    }

    async fn candidates_starting_with(
        &mut self,
        project: ProjectId,
        start: &CandidateStart,
        most: u32,
    ) -> StoreResult<Vec<CandidateDigest>> {
        let statement = sqlx::query(
            "SELECT DISTINCT candidate FROM candidate_proposals WHERE project_id = ?1 \
             AND substr(candidate, 1, length(?2)) = ?2 ORDER BY candidate LIMIT ?3",
        )
        .bind(int(project.get())?)
        .bind(start.as_str().to_owned())
        .bind(i64::from(most));
        let rows = self.all(statement).await?;
        rows.iter().map(digest).collect()
    }

    async fn recipients_in_use(&mut self, project: ProjectId) -> StoreResult<Vec<RecipientName>> {
        let statement = sqlx::query(
            "SELECT DISTINCT recipient FROM candidate_proposals WHERE project_id = ?1 \
             AND state NOT IN ('declined', 'withdrawn') ORDER BY recipient",
        )
        .bind(int(project.get())?);
        let rows = self.all(statement).await?;
        let recipient =
            |row: &SqliteRow| Fields::of(row, TABLE).parse("recipient", RecipientName::parse);
        rows.iter().map(recipient).collect()
    }

    async fn open_proposals_to(
        &mut self,
        project: ProjectId,
        recipient: &RecipientName,
    ) -> StoreResult<Vec<Proposal>> {
        let statement = sqlx::query(proposals_where!(
            "recipient = ?2 AND closed_at IS NULL ORDER BY id"
        ))
        .bind(int(project.get())?)
        .bind(recipient.as_str().to_owned());
        self.all(statement).await?.iter().map(proposal).collect()
    }

    async fn open_proposals_led_by(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<Proposal>> {
        let statement = sqlx::query(proposals_where!(
            "hand_by = ?2 AND closed_at IS NULL ORDER BY id"
        ))
        .bind(int(project.get())?)
        .bind(int(member.get())?);
        self.all(statement).await?.iter().map(proposal).collect()
    }

    async fn proposals(
        &mut self,
        project: ProjectId,
        listed: ProposalsListed,
        most: u32,
    ) -> StoreResult<Vec<Proposal>> {
        let statement = match listed {
            ProposalsListed::Open => sqlx::query(proposals_where!(
                "closed_at IS NULL ORDER BY id DESC LIMIT ?2"
            )),
            ProposalsListed::Closed => sqlx::query(proposals_where!(
                "closed_at IS NOT NULL ORDER BY closed_at DESC, id DESC LIMIT ?2"
            )),
            ProposalsListed::All => sqlx::query(proposals_where!("TRUE ORDER BY id DESC LIMIT ?2")),
        };
        let statement = statement.bind(int(project.get())?).bind(i64::from(most));
        self.all(statement).await?.iter().map(proposal).collect()
    }

    async fn open_proposals_in_brief(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<OpenProposal>> {
        let statement = sqlx::query(
            "SELECT id, candidate, recipient, made_by, made_at, state, approved_by, approved_at \
             FROM candidate_proposals WHERE project_id = ?1 AND closed_at IS NULL ORDER BY id",
        )
        .bind(int(project.get())?);
        let rows = self.all(statement).await?;
        rows.iter().map(open_in_brief).collect()
    }

    async fn has_proposals(&mut self, project: ProjectId) -> StoreResult<bool> {
        let statement =
            sqlx::query("SELECT 1 FROM candidate_proposals WHERE project_id = ?1 LIMIT 1")
                .bind(int(project.get())?);
        Ok(self.optional(statement).await?.is_some())
    }

    async fn published_among(
        &mut self,
        project: ProjectId,
        candidates: &BTreeSet<CandidateDigest>,
    ) -> StoreResult<Vec<CandidateDigest>> {
        let statement = sqlx::query(
            "SELECT DISTINCT candidate FROM candidate_proposals WHERE project_id = ?1 \
             AND state = ?2 AND candidate IN (SELECT value FROM json_each(?3)) ORDER BY candidate",
        )
        .bind(int(project.get())?)
        .bind(PUBLISHED)
        .bind(json(candidates)?);
        let rows = self.all(statement).await?;
        rows.iter().map(digest).collect()
    }

    async fn last_ended_at(
        &mut self,
        project: ProjectId,
        recipient: &RecipientName,
        end: PublicationEnd,
        before: Option<OffsetDateTime>,
    ) -> StoreResult<Option<Proposal>> {
        let state = match end {
            PublicationEnd::Published => PUBLISHED,
            PublicationEnd::Failed => FAILED,
        };
        let statement = sqlx::query(proposals_where!(
            "recipient = ?2 AND state = ?3 AND closed_at IS NOT NULL \
             AND (?4 IS NULL OR closed_at < ?4) ORDER BY closed_at DESC, id DESC LIMIT 1"
        ))
        .bind(int(project.get())?)
        .bind(recipient.as_str().to_owned())
        .bind(state)
        .bind(opt_nanos(before)?);
        let row = self.optional(statement).await?;
        row.as_ref().map(proposal).transpose()
    }

    async fn last_ends(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<BTreeMap<RecipientName, OffsetDateTime>> {
        let statement = sqlx::query(
            "SELECT recipient, MAX(closed_at) AS closed_at FROM candidate_proposals \
             WHERE project_id = ?1 AND closed_at IS NOT NULL AND state IN ('published', 'failed') \
             GROUP BY recipient",
        )
        .bind(int(project.get())?);
        let rows = self.all(statement).await?;
        let end = |row: &SqliteRow| {
            let f = Fields::of(row, TABLE);
            Ok((
                f.parse("recipient", RecipientName::parse)?,
                f.time("closed_at")?,
            ))
        };
        rows.iter().map(end).collect()
    }

    async fn delete_old_proposals(
        &mut self,
        project: ProjectId,
        closed_before: OffsetDateTime,
    ) -> StoreResult<u64> {
        let statement = sqlx::query(
            "DELETE FROM candidate_proposals AS old \
             WHERE project_id = ?1 AND closed_at < ?2 \
             AND NOT (state IN ('published', 'failed') AND NOT EXISTS ( \
                 SELECT 1 FROM candidate_proposals AS later \
                 WHERE later.project_id = old.project_id AND later.recipient = old.recipient \
                 AND later.state = old.state \
                 AND (later.closed_at, later.id) > (old.closed_at, old.id)))",
        )
        .bind(int(project.get())?)
        .bind(nanos(closed_before)?);
        self.run(statement).await
    }
}
