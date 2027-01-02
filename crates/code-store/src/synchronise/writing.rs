//! Writing what a synchronisation found to do.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, params};
use yw_code_model::digest::Digest;
use yw_code_model::facts::{Condition, FileFacts};
use yw_code_model::names::RelativePath;
use yw_code_model::reader::Used;
use yw_code_model::touched::{Side, touched};

use super::files::{Member, settle_conditions};
use super::preparing::{Files, Found, Job};
use super::{Plan, Task, Wanted};
use crate::error::StoreError;
use crate::facts::{self, Recipe};
use crate::kept::used_bindings;
use crate::report::{Reanalysis, Reason, SyncReport};
use crate::view::{self, View};
use crate::{evidence, kept, positions};

/// The id of the facts of a file, and the conditions it stands under.
type State = (i64, Vec<Condition>);

/// A file that turned from one state into another. A side is none where the view does not hold it.
struct Turned {
    path: RelativePath,
    before: Option<State>,
    after: Option<State>,
}

/// A file whose facts are kept, before it stands in the view.
struct Taken {
    content: Digest,
    size: u64,
    facts: i64,
    lent: bool,
}

impl Plan<'_> {
    /// Writes the view with the files of the jobs, and says what was done.
    pub(super) fn write(
        mut self,
        db: &Connection,
        task: &Task<'_>,
        jobs: &[Job<'_>],
        files: &mut Files,
    ) -> Result<SyncReport, StoreError> {
        let new = self.view.is_none();
        let packages = match &self.view {
            Some(view) => view::packages(db, view.id)?,
            None => Vec::new(),
        };
        let (view, shelf) = match &self.view {
            Some(view) => (view.id, view.shelf),
            None => View::make(db, task.order.key, task.listing)?,
        };
        // Facts that are made anew may be of a shape that nobody can read here, or damaged, and so may
        // what was resolved by them: none of it is read to find out what may stay.
        let [resolver, facts, requested] =
            [Reason::Resolver, Reason::FactsVersion, Reason::Requested]
                .map(|reason| self.reasons.contains_key(&reason));
        if resolver || facts || requested {
            let files = kept::forget_all(db, view)?;
            if resolver {
                self.reasons.insert(Reason::Resolver, files);
            }
        }
        let taken = self.take(db, task, shelf, jobs, files)?;
        let turned = self.write_files(db, view, taken)?;
        if kept::is_any(db, view)? {
            forget_touched(db, view, &turned)?;
        }
        if !new && packages != task.listing.packages {
            let files = kept::forget(db, view, &BTreeSet::from([Used::Packages]))?;
            self.reasons.insert(Reason::Packages, files);
        }
        // What was said of local files was said of exactly those that were there: any other file may
        // lead a name elsewhere. The word of a program that is not allowed counts for nothing.
        let dropped = evidence::drop_void(db, view, task.order.allowed)?;
        let settled = evidence::settle(db, view)?;
        if settled.is_some() || !dropped.is_empty() {
            let files = settled
                .unwrap_or_default()
                .into_iter()
                .chain(dropped)
                .collect();
            let files = kept::forget(db, view, &used_bindings(files))?;
            self.reasons.insert(Reason::Evidence, files);
        }
        self.report.reanalysed = self
            .reasons
            .iter()
            .map(|(reason, files)| Reanalysis {
                reason: *reason,
                files: *files,
            })
            .collect();
        view::write_listing(db, view, task.listing, task.versions, &self.report)?;
        view::is_asked(db, view)?;
        view::seal(db, view, &task.order.key.shelf.repository)?;
        facts::sweep(db, facts::MOST_UNUSED)?;
        Ok(self.report)
    }

    /// Keeps the facts of the files as they become ready, and gives each file by its job.
    fn take(
        &mut self,
        db: &Connection,
        task: &Task<'_>,
        shelf: i64,
        jobs: &[Job<'_>],
        files: &mut Files,
    ) -> Result<BTreeMap<usize, Taken>, StoreError> {
        let mut taken = BTreeMap::new();
        while let Some((place, file)) = files.next()? {
            let Some(job) = jobs.get(place) else { continue };
            let (facts, lent) = match file.facts {
                Found::Parsed(facts) => {
                    self.report.reused += 1;
                    (facts, false)
                }
                Found::Lent(facts) => {
                    self.report.from_base += 1;
                    (facts, true)
                }
                Found::Made(encoded) => {
                    // Whoever asks for a rebuild does not trust what is kept.
                    let facts = if task.order.requested {
                        encoded.put_anew(db, shelf)?
                    } else {
                        encoded.put(db, shelf)?
                    };
                    let recipe = Recipe {
                        shelf,
                        path: &job.listed.path,
                        language: &job.listed.language,
                        version: task.versions.facts,
                        grammar: job.grammar,
                    };
                    recipe.is_parsed(db, file.content, facts)?;
                    self.report.parsed += 1;
                    *self.reasons.entry(job.reason).or_default() += 1;
                    (facts, false)
                }
            };
            taken.insert(
                place,
                Taken {
                    content: file.content,
                    size: file.size,
                    facts,
                    lent,
                },
            );
        }
        Ok(taken)
    }

    /// Writes the files of the view, and says which of them turned into something else.
    fn write_files(
        &mut self,
        db: &Connection,
        view: i64,
        mut taken: BTreeMap<usize, Taken>,
    ) -> Result<Vec<Turned>, StoreError> {
        let wanted = std::mem::take(&mut self.wanted);
        let known: Vec<Option<u64>> = wanted
            .iter()
            .map(|file| file.before.as_ref().map(|before| before.id))
            .collect();
        let (ids, moved) = match positions::between(&known) {
            Some(ids) => (ids, false),
            None => {
                // The ids are given out anew, so nothing that names one can stay.
                kept::forget_all(db, view)?;
                db.execute("DELETE FROM files WHERE view = ?1", [view])?;
                let none = vec![None; known.len()];
                (positions::between(&none).unwrap_or_default(), true)
            }
        };
        let mut turned = Vec::new();
        for (path, member) in std::mem::take(&mut self.gone) {
            db.prepare_cached("DELETE FROM files WHERE view = ?1 AND path = ?2")?
                .execute(params![view, path.as_str()])?;
            self.report.removed += 1;
            turned.push(Turned {
                path,
                before: Some((member.facts, member.conditions)),
                after: None,
            });
        }
        let mut states = BTreeMap::new();
        for (id, file) in ids.into_iter().zip(wanted) {
            let Wanted {
                listed,
                before,
                job,
            } = file;
            let state = before
                .as_ref()
                .map(|member| (member.facts, member.conditions.clone()));
            let read = job.and_then(|job| taken.remove(&job));
            let now = match (read, before) {
                (Some(read), before) => Some(Member {
                    id,
                    stamp: listed.stamp.clone(),
                    content: read.content,
                    size: read.size,
                    language: listed.language.clone(),
                    facts: read.facts,
                    lent: read.lent,
                    // Those of before stand until all files are written and theirs are known.
                    conditions: before.map(|before| before.conditions).unwrap_or_default(),
                }),
                (None, Some(member)) if moved => Some(Member { id, ..member }),
                (None, _) => None,
            };
            if let Some(now) = now {
                now.write(db, view, &listed.path)?;
            }
            states.insert(id, (listed, state));
        }
        for (id, facts, conditions) in settle_conditions(db, view)? {
            if let Some((listed, before)) = states.remove(&id) {
                let after = Some((facts, conditions));
                if before != after {
                    turned.push(Turned {
                        path: listed.path.clone(),
                        before,
                        after,
                    });
                }
            }
        }
        Ok(turned)
    }
}

/// Drops the resolutions that asked for something the files now answer otherwise.
fn forget_touched(db: &Connection, view: i64, turned: &[Turned]) -> Result<(), StoreError> {
    let mut used = BTreeSet::new();
    for Turned {
        path,
        before,
        after,
    } in turned
    {
        let before = facts_of(db, before.as_ref())?;
        let after = facts_of(db, after.as_ref())?;
        let [before, after] = [&before, &after].map(|state| {
            state
                .as_ref()
                .map(|(facts, conditions)| Side { facts, conditions })
        });
        used.extend(touched(path, before.as_ref(), after.as_ref()));
    }
    kept::forget(db, view, &used)?;
    Ok(())
}

fn facts_of<'s>(
    db: &Connection,
    state: Option<&'s State>,
) -> rusqlite::Result<Option<(FileFacts, &'s [Condition])>> {
    state
        .map(|(facts, conditions)| Ok((facts::get(db, *facts)?, conditions.as_slice())))
        .transpose()
}
