//! Whether a document may lie at a path, and whose the path and its name were.

use std::collections::BTreeSet;

use yw_domain::document::{
    Directory, Document, DocumentPath, FormerPath, Leads, LinkForm, PathTaken, Target,
};
use yw_domain::ids::{DocumentId, VersionId};

use super::desk::{Desk, MOST_TRIES};
use super::finding::{lacks, named};
use super::meaning::directory_of;
use super::{DocumentPlace, Naming};
use crate::error::{AppError, DocumentRefused};
use crate::ports::StoreResult;
use crate::records::DocumentsWithPaths;
use crate::work::Work;

/// The most notes that a request looks through by itself before it takes a former path of another document.
/// More of them are left to the pass that runs beside the requests.
pub(super) const MOST_AT_ONCE: u64 = 50;

/// The most documents that a refusal names.
const MOST_NAMED: usize = 20;

/// Whether a document may lie at a path.
pub(super) enum Admitted {
    /// It may.
    Yes(Work, Place),
    /// This one lies there.
    No(Work, Document),
    /// Links were looked through meanwhile, so what the request read is to be read again.
    Again,
}

/// A path that a document may take.
pub(super) struct Place {
    /// What has or had the name in the path.
    pub(super) named: DocumentsWithPaths,
    /// The documents to which the path or the name belonged once.
    pub(super) before: BTreeSet<DocumentId>,
}

impl Desk {
    /// Looks whether a document may lie at `path`: a new one, or the one of this id. It may not take from
    /// another one a path or a name by which links still mean that one.
    ///
    /// # Errors
    /// [`DocumentRefused::BeingRewritten`] while such links are being rewritten;
    /// [`DocumentRefused::PathLinked`] when some cannot be.
    pub(super) async fn admit(
        &self,
        mut work: Work,
        path: &DocumentPath,
        document: Option<DocumentId>,
    ) -> Result<Admitted, AppError> {
        let project = work.project_id();
        let named = named(&mut work, path).await?;
        let owners = match directory_of(&named).admits(path, document) {
            Ok(owners) => owners,
            Err(PathTaken::By(id)) => {
                let there = one_of(&named, id)?;
                return Ok(Admitted::No(work, there));
            }
            Err(PathTaken::BeingRewritten(id)) => {
                let rewriting = former_of(&named, |former| {
                    former.document == id && former.is_rewriting
                });
                let left = left_to_look(&mut work, &rewriting).await?;
                return Err(being_rewritten(path, &one_of(&named, id)?, left));
            }
        };
        let name = path.name_key();
        let mut asked = former_of(&named, |former| {
            owners.contains(&former.document) && former.path.name_key() == name
        });
        let left = left_to_look(&mut work, &asked).await?;
        if left > MOST_AT_ONCE {
            let owner = asked.first().map(|former| one_of(&named, former.document));
            let owner = owner.ok_or_else(|| lacks("the former path", path))??;
            for former in asked {
                let former = FormerPath {
                    is_rewriting: true,
                    ..former
                };
                work.put_former_path(project, &former).await?;
            }
            work.commit_quietly().await?;
            return Err(being_rewritten(path, &owner, left));
        }
        if left > 0 {
            drop(work);
            for _ in 0..MOST_TRIES {
                match self.look_through(project, &asked).await? {
                    Some(further) => asked = further,
                    None => break,
                }
            }
            return Ok(Admitted::Again);
        }
        for former in &asked {
            let linking = work.links_left(project, former.document, &former.path);
            let linking = linking.await?;
            let within = living(&mut work, &linking).await?;
            if !within.is_empty() {
                return Err(DocumentRefused::PathLinked {
                    asked: path.clone(),
                    path: one_of(&named, former.document)?.path,
                    within,
                }
                .into());
            }
        }
        let before = owners;
        Ok(Admitted::Yes(work, Place { named, before }))
    }
}

/// Makes `path` nobody's former path: a document lies there from now on.
pub(super) async fn take_path(
    work: &mut Work,
    former: &[FormerPath],
    path: &DocumentPath,
) -> StoreResult<()> {
    let project = work.project_id();
    let key = path.key();
    for former in former.iter().filter(|former| former.path.key() == key) {
        work.delete_former_path(project, former.document, &former.path)
            .await?;
    }
    Ok(())
}

/// Whose the name in `path` is besides `document`, where the documents lie as in `directory`, and whose it was.
pub(super) fn naming(
    directory: &Directory,
    path: &DocumentPath,
    document: DocumentId,
    before: BTreeSet<DocumentId>,
) -> Naming {
    let place = |id: DocumentId| {
        let path = directory.path_of(id)?.clone();
        Some(DocumentPlace { id, path })
    };
    let title = Target {
        text: path.title(),
        form: LinkForm::Wiki,
    };
    let leads_to = match directory.leads(title, path) {
        Leads::To(id) => place(id),
        Leads::Among(_) | Leads::Nowhere => None,
    };
    let others = directory.namesakes(path, document);
    Naming {
        others: others.into_iter().filter_map(place).collect(),
        leads_to,
        before: before.into_iter().filter_map(place).collect(),
    }
}

fn one_of(named: &DocumentsWithPaths, id: DocumentId) -> Result<Document, AppError> {
    let mut documents = named.documents.iter();
    let found = documents.find(|document| document.id == id).cloned();
    found.ok_or_else(|| lacks("the document", id))
}

fn former_of(
    named: &DocumentsWithPaths,
    is_asked: impl Fn(&FormerPath) -> bool,
) -> Vec<FormerPath> {
    let former = named.former.iter();
    former.filter(|former| is_asked(former)).cloned().collect()
}

/// How many notes were changed since all were looked through for each of these paths.
async fn left_to_look(work: &mut Work, former: &[FormerPath]) -> StoreResult<u64> {
    let through: Option<VersionId> = former.iter().map(|former| former.through).min();
    let project = work.project_id();
    match through {
        Some(through) => work.note_count_after(project, through).await,
        None => Ok(0),
    }
}

/// Where those of these documents lie that are not removed: the first ones.
async fn living(work: &mut Work, documents: &[DocumentId]) -> StoreResult<Vec<DocumentPath>> {
    let project = work.project_id();
    let mut living = Vec::new();
    for id in documents {
        let document = work.document(project, *id).await?;
        living.extend(
            document
                .filter(|document| document.removed_at.is_none())
                .map(|document| document.path),
        );
        if living.len() == MOST_NAMED {
            break;
        }
    }
    Ok(living)
}

fn being_rewritten(asked: &DocumentPath, meant: &Document, left: u64) -> AppError {
    DocumentRefused::BeingRewritten {
        asked: asked.clone(),
        path: meant.path.clone(),
        left,
    }
    .into()
}
