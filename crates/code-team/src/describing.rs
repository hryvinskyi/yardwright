//! Giving the definitions of published snapshots the vectors by which they are compared.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use yw_app::ports::{EmbedError, Embedder, TextRole};
use yw_code_model::digest::Digest;
use yw_code_model::names::RelativePath;
use yw_code_model::publication::{SnapshotRef, Target, VectorSet};
use yw_code_model::reader::SymbolId;
use yw_code_model::snapshot::Shelf;
use yw_domain::ids::ProjectId;

use crate::blocking::{Lane, done};
use crate::chosen::{Choice, Described};
use crate::dependencies::Dependencies;
use crate::error::CodeError;
use crate::project::ProjectView;
use crate::shelf;

/// The most definitions of a repository that are compared by meaning.
pub const MOST_DESCRIBED: usize = 50_000;

/// How many texts the model gets at once.
pub const DESCRIBE_BATCH: usize = 32;

/// How many files are looked through at once.
const FILES_AT_ONCE: usize = 50;

/// How many definitions are given vectors at once that are there already.
const GIVEN_AT_ONCE: usize = 1000;

/// Describes the definitions of the snapshots that default branches name, in small steps, so that
/// whoever runs it can do something else between two of them. The model makes the vector of a text
/// once for all snapshots of a repository.
pub struct DescribeDefinitions {
    deps: Dependencies,
    embedder: Arc<dyn Embedder>,
    /// The model by its name and version.
    model: String,
    most: usize,
    /// The snapshots that are not finished. The first one is gone on with.
    works: VecDeque<Work>,
}

/// A snapshot and the branch that names it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Named {
    branch: Target,
    snapshot: SnapshotRef,
}

/// How far the work on one snapshot is.
struct Work {
    of: Named,
    stage: Stage,
}

enum Stage {
    /// The files behind this one are still to be looked through.
    Choosing {
        after: Option<RelativePath>,
        choice: Choice,
    },
    /// The definitions are known.
    Giving {
        /// Those of which it is not known whether there are vectors for them.
        asked: VecDeque<Described>,
        /// The texts of which there are none.
        lacking: BTreeMap<Digest, Lacking>,
        left_out: u64,
    },
}

/// A text without a vector, and the definitions that it describes.
struct Lacking {
    text: String,
    definitions: Vec<SymbolId>,
}

/// Whether there is more to do for a snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Left {
    Something,
    Nothing,
}

impl DescribeDefinitions {
    /// Builds the use case from its ports; none when there is no model.
    pub fn new(deps: &Dependencies) -> Option<Self> {
        Self::of_at_most(deps, MOST_DESCRIBED)
    }

    /// The same, with at most so many definitions of a repository.
    pub(crate) fn of_at_most(deps: &Dependencies, most: usize) -> Option<Self> {
        let embedder = deps.meaning.embedder()?.clone();
        Some(Self {
            deps: deps.clone(),
            model: embedder.model().to_string(),
            embedder,
            most,
            works: VecDeque::new(),
        })
    }

    /// Finds the snapshots that default branches name and that have no finished set of vectors of
    /// the model. Work that is under way on one of them goes on. It answers the projects whose
    /// records could not be read; the others are looked at.
    ///
    /// # Errors
    /// [`CodeError`] when the projects cannot be listed or the archive cannot be read.
    pub async fn look(&mut self) -> Result<Vec<(ProjectId, CodeError)>, CodeError> {
        let at = self.deps.clock.now();
        let mut tx = self.deps.store.read().await?;
        let (mut branches, mut failed) = (Vec::new(), Vec::new());
        for project in tx.live_project_ids().await? {
            let view = ProjectView::read(&mut *tx, &self.deps.hot_rules, project, at).await;
            match view.and_then(|view| view.as_ref().map_or(Ok(Vec::new()), default_branches)) {
                Ok(of_project) => branches.extend(of_project),
                Err(error) => failed.push((project, error)),
            }
        }
        drop(tx);
        let (deps, model) = (self.deps.clone(), self.model.clone());
        let find = move || {
            let mut unfinished = Vec::new();
            for (shelf, branch) in branches {
                let Some(named) = named_by(&deps, shelf, branch)? else {
                    continue;
                };
                let set = deps.vectors.set(&named.snapshot, &model);
                if if_there(set.map_err(CodeError::from))?.is_some_and(|set| set.is_none()) {
                    unfinished.push(named);
                }
            }
            Ok(unfinished)
        };
        let unfinished = done(&*self.deps.blocking, Lane::Describe, find).await?;
        self.works.retain(|work| unfinished.contains(&work.of));
        for of in unfinished {
            if !self.works.iter().any(|work| work.of == of) {
                self.works.push_back(Work::on(of));
            }
        }
        Ok(failed)
    }

    /// Does the next small part of the work: looks through some files, or gives the model one batch
    /// of texts. It answers whether there is more. A snapshot whose branch names another one by now
    /// is left, and the vectors that were made for it serve the next one.
    ///
    /// # Errors
    /// [`CodeError`] when the model or the archive fails. The same part is tried again after what
    /// else there is to do.
    pub async fn step(&mut self) -> Result<bool, CodeError> {
        let Some(mut work) = self.works.pop_front() else {
            return Ok(false);
        };
        match self.go_on(&mut work).await {
            Ok(Left::Something) => self.works.push_front(work),
            Ok(Left::Nothing) => {}
            Err(error) => {
                self.works.push_back(work);
                return Err(error);
            }
        }
        Ok(!self.works.is_empty())
    }

    async fn go_on(&self, Work { of, stage }: &mut Work) -> Result<Left, CodeError> {
        match stage {
            Stage::Choosing { after, choice } => {
                let looked = self.look_through(of, after.clone()).await?;
                let Some((more, last)) = looked else {
                    return Ok(Left::Nothing);
                };
                choice.join(more, self.most);
                if last.is_some() {
                    *after = last;
                } else {
                    let (chosen, left_out) = std::mem::take(choice).end(self.most);
                    *stage = Stage::Giving {
                        asked: chosen.into(),
                        lacking: BTreeMap::new(),
                        left_out,
                    };
                }
                Ok(Left::Something)
            }
            Stage::Giving { asked, lacking, .. } if !asked.is_empty() => {
                self.give(of, asked, lacking).await
            }
            Stage::Giving { lacking, .. } if !lacking.is_empty() => {
                self.describe(of, lacking).await
            }
            Stage::Giving { left_out, .. } => {
                let (model, left_out) = (self.model.clone(), *left_out);
                let finish = move |deps: &Dependencies, snapshot: &SnapshotRef| {
                    let set = VectorSet { left_out };
                    Ok(deps.vectors.finish(snapshot, &model, set)?)
                };
                self.on(of, finish).await?;
                Ok(Left::Nothing)
            }
        }
    }

    /// Looks through the files behind one, and gives the last of them when there are more.
    async fn look_through(
        &self,
        of: &Named,
        after: Option<RelativePath>,
    ) -> Result<Option<(Choice, Option<RelativePath>)>, CodeError> {
        let most = self.most;
        let look = move |deps: &Dependencies, snapshot: &SnapshotRef| {
            let graph = deps.reads.reader(snapshot)?;
            let packages = graph.packages()?;
            let files = graph.files(after.as_ref(), FILES_AT_ONCE)?;
            let mut choice = Choice::default();
            for row in &files.rows {
                if let Some(facts) = graph.facts(row.file.id)? {
                    choice.add(&row.file, &facts, &packages, most);
                }
            }
            let last = files.rows.last().filter(|_| files.more);
            Ok((choice, last.map(|row| row.file.path.clone())))
        };
        self.on(of, look).await
    }

    /// Gives definitions the vectors that are there, and notes the texts of which there are none.
    async fn give(
        &self,
        of: &Named,
        asked: &mut VecDeque<Described>,
        lacking: &mut BTreeMap<Digest, Lacking>,
    ) -> Result<Left, CodeError> {
        let some = asked.iter().take(GIVEN_AT_ONCE);
        let some: Vec<_> = some.map(|one| (one.definition, one.digest())).collect();
        let Some(missing) = self.keep(of, some.clone(), Vec::new()).await? else {
            return Ok(Left::Nothing);
        };
        for (one, (definition, digest)) in asked.drain(..some.len()).zip(some) {
            if missing.contains(&digest) {
                let text = lacking.entry(digest).or_insert_with(|| Lacking {
                    text: one.text,
                    definitions: Vec::new(),
                });
                text.definitions.push(definition);
            }
        }
        Ok(Left::Something)
    }

    /// Has the model make the vectors of some texts.
    async fn describe(
        &self,
        of: &Named,
        lacking: &mut BTreeMap<Digest, Lacking>,
    ) -> Result<Left, CodeError> {
        let (mut texts, mut digests, mut described) = (Vec::new(), Vec::new(), Vec::new());
        for (digest, one) in lacking.iter().take(DESCRIBE_BATCH) {
            texts.push(one.text.clone());
            digests.push(*digest);
            let definitions = one.definitions.iter();
            described.extend(definitions.map(|definition| (*definition, *digest)));
        }
        let vectors = self.embedder.embed(&texts, TextRole::Document).await?;
        if vectors.len() != texts.len() {
            return Err(CodeError::Model(EmbedError::Count {
                asked: texts.len(),
                answered: vectors.len(),
            }));
        }
        let vectors = vectors.iter().map(|vector| vector.values().to_vec());
        let made = digests.iter().copied().zip(vectors).collect();
        if self.keep(of, described, made).await?.is_none() {
            return Ok(Left::Nothing);
        }
        for digest in digests {
            lacking.remove(&digest);
        }
        Ok(Left::Something)
    }

    /// Keeps vectors, gives definitions theirs and answers the texts of which there are none.
    async fn keep(
        &self,
        of: &Named,
        described: Vec<(SymbolId, Digest)>,
        made: Vec<(Digest, Vec<f32>)>,
    ) -> Result<Option<BTreeSet<Digest>>, CodeError> {
        let model = self.model.clone();
        let keep = move |deps: &Dependencies, snapshot: &SnapshotRef| {
            let missing = deps.vectors.describe(snapshot, &model, &described, &made)?;
            Ok(missing.into_iter().collect())
        };
        self.on(of, keep).await
    }

    /// Does work on a snapshot; none when the snapshot is gone, or its branch names another one
    /// after the work. What was written by then stays.
    async fn on<T: Send + 'static>(
        &self,
        of: &Named,
        work: impl FnOnce(&Dependencies, &SnapshotRef) -> Result<T, CodeError> + Send + 'static,
    ) -> Result<Option<T>, CodeError> {
        let (deps, of) = (self.deps.clone(), of.clone());
        let job = move || {
            let Some(worked) = if_there(work(&deps, &of.snapshot))? else {
                return Ok(None);
            };
            let shelf = of.snapshot.shelf.clone();
            let now = named_by(&deps, shelf, of.branch.clone())?;
            Ok((now == Some(of)).then_some(worked))
        };
        done(&*self.deps.blocking, Lane::Describe, job).await
    }
}

impl Work {
    fn on(of: Named) -> Self {
        Self {
            of,
            stage: Stage::Choosing {
                after: None,
                choice: Choice::default(),
            },
        }
    }
}

/// The default branches of a project's repositories, each with its shelf.
fn default_branches(view: &ProjectView) -> Result<Vec<(Shelf, Target)>, CodeError> {
    let mut branches = Vec::new();
    for spec in view.settings.repos() {
        if let Some(shelf) = view.shelf_of(&spec.id) {
            let branch = view.default_branch(&spec.id)?.name;
            branches.push((shelf, Target::Branch(branch.to_string())));
        }
    }
    Ok(branches)
}

/// The snapshot that a branch names.
fn named_by(deps: &Dependencies, shelf: Shelf, branch: Target) -> Result<Option<Named>, CodeError> {
    let states = deps.archive.targets(&shelf)?;
    let snapshot = shelf::newest(&states, &branch).map(|generation| generation.snapshot);
    Ok(snapshot.map(|snapshot| Named {
        branch,
        snapshot: SnapshotRef { shelf, snapshot },
    }))
}

/// What came of work on a snapshot; none when it is gone.
fn if_there<T>(worked: Result<T, CodeError>) -> Result<Option<T>, CodeError> {
    match worked {
        Err(CodeError::ViewExpired) => Ok(None),
        worked => worked.map(Some),
    }
}
