//! Saying that what a paragraph states is so in the code.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::document::{ContentDigest, Document};
use yw_domain::ids::CheckId;
use yw_domain::item::SendingKey;
use yw_domain::repo::RepoId;
use yw_domain::run::RunKey;
use yw_domain::statement::{
    AddressText, CheckLevel, CheckWords, CheckedAddress, GoneReason, InForce, KeptCheck,
    KnownAddress, StatementCheck,
};
use yw_notes::{Fingerprint, Note};

use super::evidence::{Claimed, OfferedAddress, SeenAddress};
use super::standing::force_of;
use super::{digest_of, written_in};
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused, StatementRefused};
use crate::ports::{AddressAsked, CodeProofs};
use crate::records::{CheckFilter, CheckSending, DocumentAt};
use crate::use_cases::documents::content::{MARKS, REFUSAL, shown};
use crate::use_cases::documents::desk::{Desk, Hand, MOST_TRIES};
use crate::use_cases::documents::finding::{found, lacks, latest_text};
use crate::use_cases::documents::sending::Asked;
use crate::work::Work;

/// What somebody checked, and what it rests on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmStatementInput {
    /// The document.
    pub document: DocumentAt,
    /// The paragraph, by what it said when they read it.
    pub paragraph: Fingerprint,
    /// The commits that they looked at. Of a repository without one, its default branch as it is now.
    pub commits: BTreeMap<RepoId, CommitSha>,
    /// What the statement rests on, as far as its own text does not say that.
    pub addresses: Vec<OfferedAddress>,
    /// The addresses in the paragraph on which it does not rest.
    pub left_out: BTreeSet<AddressText>,
    /// What they say to it.
    pub said: Option<CheckWords>,
    /// The key of this sending: the same one sent again makes no other check.
    pub key: SendingKey,
    /// The run whose agent checked it.
    pub run: Option<RunKey>,
}

/// Keeps that a member, or the agent of a run of theirs, held a paragraph against the code and found it true. Its
/// proof is that of the published code graph, and that of their machine only where the graph has none.
pub struct ConfirmStatement {
    desk: Desk,
    proofs: Arc<dyn CodeProofs>,
}

/// A paragraph as it was when its addresses were looked up.
struct Read {
    document: Document,
    written: BTreeSet<AddressText>,
    /// The addresses that led somewhere once, with what each lacks when it leads nowhere.
    known: BTreeMap<AddressText, GoneReason>,
    readable: BTreeSet<RepoId>,
}

impl ConfirmStatement {
    /// Builds the use case.
    pub fn new(deps: &Dependencies, proofs: Arc<dyn CodeProofs>) -> Self {
        let desk = Desk::new(deps);
        Self { desk, proofs }
    }

    /// Keeps the check, and answers it as it is kept.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a document or a run of the caller's
    /// that does not exist; [`AppError::Statement`] when there is no proof of what the paragraph says;
    /// [`AppError::Document`] for a document that is removed or no note and for a key that was given to another
    /// request; [`AppError::Store`] when the store or the code graphs fail.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: ConfirmStatementInput,
    ) -> Result<KeptCheck, AppError> {
        let hand = Hand {
            actor,
            run: input.run.as_ref(),
        };
        let asked = asked_for(&input);
        self.desk.gather_at(hand, &input.document).await?;
        for _ in 0..MOST_TRIES {
            let mut work = self.desk.look(hand).await?;
            if let Some(done) = done_before(&mut work, hand, &input.key, &asked).await? {
                return Ok(done);
            }
            let read = self.read(&mut work, actor, &input).await?;
            let project = work.project_id();
            drop(work);
            let claimed = Claimed::of(
                &read.written,
                input.addresses.clone(),
                &input.left_out,
                &input.commits,
            )?;
            let asked_of = claimed.asked();
            let answers = self.proofs.prove(project, &input.commits, &asked_of);
            let addresses = claimed.proven(answers.await?, &read.readable, &read.known)?;
            let today = self.proofs.today(project, &addresses).await?;
            let now = self.desk.now();
            let in_force = force_of(&addresses, &today, now);
            let keep = self.keep(hand, &input, &asked, &read, (addresses, in_force), now);
            if let Some(kept) = keep.await? {
                return Ok(kept);
            }
        }
        Err(DocumentRefused::Busy.into())
    }

    async fn read(
        &self,
        work: &mut Work,
        actor: &Actor,
        input: &ConfirmStatementInput,
    ) -> Result<Read, AppError> {
        let project = work.project_id();
        let document = found(work, &input.document).await?;
        let text = latest_text(work, &document).await?;
        let known = work.known_addresses(project, document.id).await?;
        let paragraph = input.paragraph;
        let written = self.desk.aside(move || written_by(&text, paragraph));
        Ok(Read {
            written: written.await??,
            known: known.into_iter().map(reason_when_gone).collect(),
            readable: self.desk.readable_repos(work, actor).await?,
            document,
        })
    }

    /// Stores the check; `None` when the document was changed since it was read.
    async fn keep(
        &self,
        hand: Hand<'_>,
        input: &ConfirmStatementInput,
        asked: &ContentDigest,
        read: &Read,
        (addresses, in_force): (Vec<CheckedAddress>, Option<InForce>),
        now: OffsetDateTime,
    ) -> Result<Option<KeptCheck>, AppError> {
        let mut work = self.desk.begin(hand).await?;
        if let Some(done) = done_before(&mut work, hand, &input.key, asked).await? {
            return Ok(Some(done));
        }
        let document = found(&mut work, &DocumentAt::Id(read.document.id)).await?;
        let is_read_as_before =
            self.desk.readable_repos(&mut work, hand.actor).await? == read.readable;
        if document.head != read.document.head || !is_read_as_before {
            return Ok(None);
        }
        let project = work.project_id();
        let last = work
            .checks(project, CheckFilter::default(), None, 1)
            .await?;
        let last = last.first().map(|last| last.check.id);
        let check = StatementCheck {
            id: self.desk.next_check(last),
            document: document.id,
            paragraph: digest_of(input.paragraph)?,
            version: document.head,
            by: hand.actor.member,
            run: input.run.clone(),
            at: now,
            said: input.said.clone(),
            addresses,
            left_out: input.left_out.iter().cloned().collect(),
        };
        work.insert_check(project, &check).await?;
        if let Some(since) = &in_force {
            work.put_in_force(project, check.id, since).await?;
        }
        let sending = CheckSending {
            by: check.by,
            key: input.key.clone(),
            asked: asked.clone(),
            check: check.id,
        };
        work.insert_check_sending(project, &sending).await?;
        work.commit_quietly().await?;
        Ok(Some(KeptCheck { check, in_force }))
    }
}

fn reason_when_gone(known: KnownAddress) -> (AddressText, GoneReason) {
    let reason = match known.symbol {
        Some(_) => GoneReason::NoSymbol,
        None => GoneReason::NoFile,
    };
    (known.written, reason)
}

/// The addresses in the paragraph, and the paragraphs that there are when it is none of them.
fn written_by(
    text: &str,
    paragraph: Fingerprint,
) -> Result<BTreeSet<AddressText>, StatementRefused> {
    let note = Note::read(text, &MARKS);
    let mut all = note.paragraphs.iter();
    match all.find(|one| one.fingerprint == paragraph) {
        Some(paragraph) => Ok(written_in(text, &note, Some(paragraph))),
        None => {
            let numbers: Vec<usize> = (0..note.paragraphs.len()).collect();
            let there = shown(text, &note, &numbers, REFUSAL);
            Err(StatementRefused::ParagraphUnknown { there })
        }
    }
}

/// The check that the same request made when it came before.
async fn done_before(
    work: &mut Work,
    hand: Hand<'_>,
    key: &SendingKey,
    asked: &ContentDigest,
) -> Result<Option<KeptCheck>, AppError> {
    let project = work.project_id();
    let sending = work.check_sending(project, hand.actor.member, key).await?;
    let Some(sending) = sending else {
        return Ok(None);
    };
    if sending.asked != *asked {
        return Err(DocumentRefused::KeyTaken.into());
    }
    let id: CheckId = sending.check;
    let check = work.check(project, id).await?;
    Ok(Some(check.ok_or_else(|| lacks("the check", id))?))
}

/// The digest of all that is asked for.
fn asked_for(input: &ConfirmStatementInput) -> ContentDigest {
    let asked = Asked::to("confirm")
        .with(input.document.to_string())
        .with(input.paragraph.to_string())
        .with_all(
            input
                .commits
                .iter()
                .map(|(repo, sha)| format!("{repo} {sha}")),
        )
        .with_all(input.left_out.iter().map(AddressText::as_str));
    let asked = input.addresses.iter().fold(asked, offered);
    asked
        .with(input.said.as_ref().map_or("", CheckWords::as_str))
        .with(input.run.as_ref().map_or("", RunKey::as_str))
        .digest()
}

/// Adds an offered address to what is asked for. An absent part is an empty one, which no present part is.
fn offered(asked: Asked, one: &OfferedAddress) -> Asked {
    let AddressAsked {
        written,
        reaches,
        repo,
        level,
    } = &one.asked;
    let asked = asked
        .with("address")
        .with(written.as_str())
        .with(reaches.as_ref().map_or("", AddressText::as_str))
        .with(repo.as_ref().map_or("", RepoId::as_str))
        .with(level.map_or("", CheckLevel::name));
    let Some(SeenAddress {
        path,
        symbol,
        proof,
    }) = &one.seen
    else {
        return asked;
    };
    asked
        .with("seen")
        .with(path)
        .with(symbol.as_deref().unwrap_or_default())
        .with(proof.level.name())
        .with(proof.digest.as_str())
        .with(proof.files.as_ref().map_or("", ContentDigest::as_str))
        .with(proof.rules.as_str())
}

#[cfg(test)]
#[path = "confirming_tests.rs"]
mod tests;
