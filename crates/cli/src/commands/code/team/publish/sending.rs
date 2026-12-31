//! Sending a snapshot: it is announced, the server gets what it does not have, checks it whole and moves
//! the branch.

use std::time::Duration;

use futures_util::stream::{self, StreamExt, TryStreamExt};
use serde::Serialize;
use tokio::time::sleep;
use yw_client::ClientError;
use yw_client::api::{PackedPack, PublishState};
use yw_code_graph::{Graph, Snapshot};
use yw_code_model::digest::Digest;
use yw_code_model::publication::{
    AskedKind, Faults, NewPublication, Pack, Pointer, PublicationState, Refusal, Requirements,
    Target,
};
use yw_code_model::snapshot::Revision;
use yw_domain::repo::RepoId;

use super::super::{Ours, Team, patiently};
use super::{Attempt, Went};
use crate::commands::code::{failure, telling};
use crate::failure::{Failure, sentence};

/// How many packs are on their way at once. The server takes no more of one member.
const AT_ONCE: usize = 4;

/// How long the check of the server is waited for, in seconds. It is asked about once in each.
const MOST_CHECKED: u32 = 600;

/// What was sent.
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Sent {
    pub packs: u64,
    /// As they were sent, compressed.
    pub bytes: u64,
    /// How many of the packs held nothing that the server did not have.
    pub had: u64,
}

impl Sent {
    const fn and(self, other: Self) -> Self {
        Self {
            packs: self.packs.saturating_add(other.packs),
            bytes: self.bytes.saturating_add(other.bytes),
            had: self.had.saturating_add(other.had),
        }
    }
}

/// One snapshot on its way.
pub struct Step<'s> {
    pub target: Target,
    pub revision: &'s Revision,
    /// Where the revision left the default branch.
    pub base: Option<&'s Revision>,
    pub out_of_order: bool,
    pub requirements: Requirements,
}

/// Sends the kept view of a commit.
pub struct Sender<'a> {
    pub team: &'a Team,
    pub graph: &'a Graph,
    /// Whether the texts of the files are sent too.
    pub texts: bool,
}

impl Sender<'_> {
    /// Announces a snapshot, sends what the server does not have, and has it checked and published.
    pub fn carry_out(&self, ours: &Ours, step: Step<'_>) -> Result<Attempt<Went>, Failure> {
        let repository = &ours.entry.repository;
        let snapshot = self.graph.snapshot(step.revision, &ours.name, self.texts);
        let snapshot = snapshot.map_err(failure)?;
        let before = ours.entry.target(&step.target);
        let went = |generation, pointer: Pointer, was_there, sent| {
            let before = before.filter(|before| before.pointer != pointer);
            Went {
                repository: repository.clone(),
                target: step.target.clone(),
                revision: step.revision.clone(),
                generation,
                replaced: before.map(|before| before.pointer.revision.clone()),
                out_of_order: step.out_of_order && before.is_some(),
                pointer,
                was_there,
                sent,
            }
        };
        // What stands there with another base is announced all the same, and the server corrects that.
        if let Some(before) = before
            && let Some(now) = before.now()
            && now.base.as_ref() == step.base
            && snapshot.manifest().generation(&step.target, now.number) == now.snapshot
        {
            let pointer = before.pointer.clone();
            return Ok(Attempt::Done(went(
                now.number,
                pointer,
                true,
                Sent::default(),
            )));
        }
        let new = NewPublication {
            target: step.target.clone(),
            base: step.base.cloned(),
            replaces: before.map(|before| before.pointer.clone()),
            out_of_order: step.out_of_order,
            requirements: step.requirements,
            manifest: snapshot.manifest().clone(),
        };
        let client = &self.team.connection.client;
        let begun = patiently(|| client.begin_code_publication(repository, &new));
        let publication = match self.team.answer(begun) {
            Ok(publication) => publication,
            Err(error) if is_moved(&error) => return Ok(Attempt::Moved),
            Err(error) => return Err(self.team.connection.failed(error)),
        };
        let sent = match publication.state {
            PublicationState::Receiving => self.send(repository, &publication.id, &snapshot)?,
            PublicationState::Checking
            | PublicationState::Published { .. }
            | PublicationState::Refused { .. }
            | PublicationState::Abandoned
            | PublicationState::Other => Sent::default(),
        };
        let ended = self
            .team
            .answer(checked(self.team, repository, &publication.id));
        match ended {
            Ok(Some(PublishState::Published {
                generation,
                pointer,
                was_there,
            })) => Ok(Attempt::Done(went(generation, pointer, was_there, sent))),
            Ok(Some(PublishState::Refused { reason, faults })) => match reason {
                Refusal::Moved => Ok(Attempt::Moved),
                Refusal::Incomplete | Refusal::Damaged | Refusal::Coverage | Refusal::Other => {
                    Err(turned_down(reason, &faults))
                }
            },
            Ok(Some(PublishState::Checking) | None) => Err(Failure::unreachable(
                "still_checking",
                "The server is still checking the snapshot, and nothing is published yet. Run the same command again: it goes on from there.",
            )),
            Err(error) if is_moved(&error) => Ok(Attempt::Moved),
            Err(error) => Err(self.team.connection.failed(error)),
        }
    }

    /// Sends the packs that the manifest promises, and the facts and texts that the server lacks.
    fn send(
        &self,
        repository: &RepoId,
        publication: &Digest,
        snapshot: &Snapshot<'_>,
    ) -> Result<Sent, Failure> {
        let packs = |packs: Vec<Pack>| packs.into_iter().map(Ok);
        let promised = snapshot.promised().map(|pack| pack.map_err(failure));
        let mut sent = self.send_all(repository, publication, promised)?;
        let texts = self.texts.then_some(AskedKind::Texts);
        for kind in [Some(AskedKind::Facts), texts].into_iter().flatten() {
            let mut after = None;
            loop {
                let client = &self.team.connection.client;
                let page = self.team.wait(patiently(|| {
                    client.missing_of_publication(repository, publication, kind, after)
                }))?;
                let asked = match kind {
                    AskedKind::Facts => snapshot.facts(&page.rows),
                    AskedKind::Texts => snapshot.texts(&page.rows),
                };
                let asked = packs(asked.map_err(failure)?);
                sent = sent.and(self.send_all(repository, publication, asked)?);
                after = page.rows.last().copied();
                if !page.more || after.is_none() {
                    break;
                }
            }
        }
        Ok(sent)
    }

    fn send_all(
        &self,
        repository: &RepoId,
        publication: &Digest,
        packs: impl Iterator<Item = Result<Pack, Failure>>,
    ) -> Result<Sent, Failure> {
        let team = self.team;
        let send = |pack: Result<Pack, Failure>| async move {
            let pack = PackedPack::of(&pack?)
                .map_err(|error| Failure::config("code_graph", sentence(&error.to_string())))?;
            let receipt = patiently(|| team.files.send_pack(repository, publication, &pack)).await;
            let receipt = receipt.map_err(|error| team.connection.failed(error))?;
            Ok(Sent {
                packs: 1,
                bytes: pack.size(),
                had: receipt.was_there.into(),
            })
        };
        let sending = stream::iter(packs).map(send).buffer_unordered(AT_ONCE);
        team.answer(sending.try_fold(Sent::default(), |all, one| async move { Ok(all.and(one)) }))
    }
}

fn is_moved(error: &ClientError) -> bool {
    error.code() == "target_moved"
}

/// Has a publication checked and waits for what that comes to; none when it takes too long.
async fn checked(
    team: &Team,
    repository: &RepoId,
    publication: &Digest,
) -> Result<Option<PublishState>, ClientError> {
    let client = &team.connection.client;
    for _ in 0..MOST_CHECKED {
        match patiently(|| client.publish_snapshot(repository, publication)).await? {
            PublishState::Checking => sleep(Duration::from_secs(1)).await,
            ended @ (PublishState::Published { .. } | PublishState::Refused { .. }) => {
                return Ok(Some(ended));
            }
        }
    }
    Ok(None)
}

/// How many of the faults are told one by one.
const MOST_FAULTS: usize = 3;

fn turned_down(reason: Refusal, faults: &Faults) -> Failure {
    let mut told = format!(
        "Nothing was published: {}. {}",
        reason.words(),
        telling::faults(faults.count)
    );
    for fault in faults.first.iter().take(MOST_FAULTS) {
        told = format!("{told} {}", telling::fault(fault));
    }
    Failure::refused("publication_refused", told)
}
