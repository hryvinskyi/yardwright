//! The conversation of a proposal: those who may approve it are told of it, and all who are in it of what
//! became of it.

use std::collections::BTreeSet;

use time::OffsetDateTime;

use yw_domain::ids::{MessageId, ProposalId, ThreadId};
use yw_domain::message::{Author, Importance, Recipients};
use yw_domain::proposal::{Proposal, ProposalEnd, PublicationFault};

use super::people::People;
use crate::error::AppError;
use crate::ports::IdGen;
use crate::public_url::PublicUrl;
use crate::records::MemberRecord;
use crate::use_cases::writing::{Posted, SystemPost, SystemReply, system_body};
use crate::work::Work;

/// What is told of a proposal.
pub(super) struct Told {
    /// What yw says.
    pub(super) lead: String,
    /// Words of somebody else, under a heading.
    pub(super) quoted: Option<(&'static str, String)>,
    /// How much it asks for attention.
    pub(super) importance: Importance,
}

/// Where the pages show the proposal: at its address, or by the name of the page on a server that does not know
/// its own address.
pub(super) fn page_of(proposal: ProposalId, public_url: Option<&PublicUrl>) -> String {
    public_url.map_or_else(
        || "on the page Candidates.".to_owned(),
        |url| {
            let address = url.join(&format!("/ui/candidates/{proposal}"));
            format!("on its page: {address}")
        },
    )
}

/// Starts the conversation of a new proposal with those of `approvers` who did not propose it, which says
/// that they decide on `page`. There is none when nobody is left.
pub(super) async fn tell_who_approve(
    work: &mut Work,
    ids: &dyn IdGen,
    people: &People,
    proposal: &Proposal,
    approvers: &[&MemberRecord],
    page: &str,
    now: OffsetDateTime,
) -> Result<Option<ThreadId>, AppError> {
    let others = approvers.iter().map(|one| one.id);
    let others: BTreeSet<_> = others.filter(|one| *one != proposal.by).collect();
    let Ok(to) = Recipients::members(others) else {
        return Ok(None);
    };
    let proposed = &proposal.proposed;
    let id = proposed.candidate.short();
    let changes = match proposed.changes.len() {
        1 => "1 change".to_owned(),
        many => format!("{many} changes"),
    };
    let lead = format!(
        "{by} proposes candidate {id} ('{name}') for '{recipient}': {changes} on '{base}', checked on {host}.\n\
         Look at it and decide {page}\n\
         Or in a terminal:\n\
         yw candidate proposal {id}\n\
         yw candidate approve {id}\n\
         yw candidate decline {id} \"<why>\"\n\
         This message allows nobody anything: only the page or the command approves.",
        by = people.handle(proposal.by)?,
        name = proposed.name,
        recipient = proposed.recipient,
        base = proposed.base.name,
        host = proposed.check.host,
    );
    let posted = SystemPost {
        ids: Posted::next(ids),
        subject: format!("Candidate {id} waits for approval: {}", proposed.recipient),
        item: None,
        on_behalf_of: Author::Member(proposal.by),
        to,
        body: system_body(&lead, None)?,
        importance: Importance::High,
        ack_required: false,
    }
    .send(work, now)
    .await?;
    Ok(Some(posted.thread))
}

/// Tells the conversation of a proposal what became of it. One that nobody was told of has none, and it may
/// have been deleted.
pub(super) async fn tell_of(
    work: &mut Work,
    ids: &dyn IdGen,
    proposal: &Proposal,
    told: Told,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let project = work.project_id();
    let Some(thread) = proposal.thread else {
        return Ok(());
    };
    if work.thread(project, thread).await?.is_none() {
        return Ok(());
    }
    let quoted = told.quoted.as_ref();
    let quoted = quoted.map(|(heading, words)| (*heading, words.as_str()));
    SystemReply {
        thread,
        message: MessageId(ids.next()),
        body: system_body(&told.lead, quoted)?,
        importance: told.importance,
        ack_required: false,
    }
    .send(work, now)
    .await
}

/// What is told of a publication that came to its end; `None` for an end that a person gave the proposal.
pub(super) fn ended(proposal: &Proposal, by: &str) -> Option<Told> {
    let recipient = &proposal.proposed.recipient;
    let failed = |lead: String, quoted| Told {
        lead,
        quoted,
        importance: Importance::High,
    };
    match &proposal.closing()?.end {
        ProposalEnd::Published {
            version,
            names_commit,
        } => {
            let unnamed = if *names_commit {
                ""
            } else {
                " The program did not tell of which commit that version is made."
            };
            Some(Told {
                lead: format!(
                    "{by} published it: version '{version}' works at '{recipient}'.{unnamed}"
                ),
                quoted: None,
                importance: Importance::Normal,
            })
        }
        ProposalEnd::Failed { fault } => match fault {
            PublicationFault::Told { why } => Some(failed(
                format!("Its publication to '{recipient}' failed. {by} led it."),
                Some(("What the program says", why.as_str().to_owned())),
            )),
            PublicationFault::OtherCommit { version, commit } => Some(failed(
                format!(
                    "Its publication to '{recipient}' failed: version '{version}' works there, made of commit \
                     {commit}, which is not the approved one. {by} led it."
                ),
                None,
            )),
            PublicationFault::NotKnown { .. } => None,
        },
        ProposalEnd::Declined { .. } | ProposalEnd::Withdrawn { .. } => None,
    }
}
