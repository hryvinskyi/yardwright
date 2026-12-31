//! Finding out whether a snapshot that arrived is whole.
//!
//! It is done pack by pack. Each step looks at the rows of one pack without keeping others from writing,
//! and then writes them to the view together with how far the check is. So it goes on where it was
//! broken off, and of two that check at one time only one does each step.

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use yw_code_model::names::Language;
use yw_code_model::publication::{
    Arrived, AskedKind, Checked, Fault, Faults, FileEntry, MOST_PACK_BYTES, Manifest, Pack,
    PackKind, PackRows,
};
use yw_code_model::reader::{Budget, Coverage};

use super::arrival::{Arrival, arrived, name_of};
use super::asked::is_there;
use super::failure::Outcome;
use crate::codec::{Hash, Json};
use crate::evidence::{self, Looked, Writing};
use crate::facts;
use crate::packed::unpack;
use crate::positions::STEP;
use crate::synchronise::files::{Member, settle_conditions};
use crate::view;

/// How far the check of an arrival is, with what was found so far.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Progress {
    stage: Stage,
    faults: Faults,
}

/// How the check stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Stage {
    /// Something is to be done.
    Open(Task),
    /// The view is whole.
    Whole(Measure),
    /// There are faults.
    Broken,
}

/// What is to be done next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Task {
    /// Comparing the packs with those that were announced.
    Packs,
    /// Looking at the rows of a pack.
    Rows { kind: PackKind, place: u32 },
    /// Working out what depends on all files at once.
    Settling,
    /// Comparing what the view rests on with what was announced.
    Inputs,
}

impl Default for Stage {
    fn default() -> Self {
        Self::Open(Task::Packs)
    }
}

/// The size of a view that is whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Measure {
    pub(crate) files: u64,
    pub(crate) bytes: u64,
    pub(crate) coverage: Coverage,
}

impl Progress {
    /// The size of the view, once it was found whole.
    pub(crate) fn whole(&self) -> Option<&Measure> {
        match &self.stage {
            Stage::Whole(measure) => Some(measure),
            Stage::Open(_) | Stage::Broken => None,
        }
    }
}

impl Task {
    /// The first pack of the first kind behind `kind` that has one.
    fn behind(manifest: &Manifest, kind: Option<PackKind>) -> Self {
        let kinds = PackKind::PROMISED.into_iter();
        let mut rest = kinds.skip_while(|next| kind.is_some_and(|kind| *next != kind));
        if kind.is_some() {
            rest.next();
        }
        rest.find(|next| {
            let summary = manifest.packs.get(next);
            summary.is_some_and(|summary| summary.packs > 0)
        })
        .map_or(Self::Settling, |kind| Self::Rows { kind, place: 0 })
    }
}

/// What a step found, what it writes, and what comes after it when nothing was found.
struct Step {
    found: Faults,
    write: Writing,
    next: Stage,
}

impl Step {
    /// A step after which there is no other.
    fn faulty(fault: Fault) -> Self {
        let mut found = Faults::default();
        found.add(fault);
        Self {
            found,
            write: Box::new(|_| Ok(())),
            next: Stage::Broken,
        }
    }
}

/// Goes on with the check of an arrival until it ends or the budget does. None when the arrival is gone.
pub(crate) fn check(
    db: &mut Connection,
    view: i64,
    budget: &dyn Budget,
) -> Outcome<Option<Checked>> {
    loop {
        let Some(arrival) = Arrival::find(db, view)? else {
            return Ok(None);
        };
        let Progress { stage, faults } = &arrival.progress;
        let task = match stage {
            Stage::Open(task) => *task,
            Stage::Whole(_) => return Ok(Some(Checked::Whole)),
            Stage::Broken => {
                return Ok(faults.refusal().map(|reason| Checked::Refused {
                    reason,
                    faults: faults.clone(),
                }));
            }
        };
        if let Some(reason) = budget.stop() {
            return Ok(Some(Checked::Stopped(reason)));
        }
        let step = arrival.step(db, task)?;
        arrival.advance(db, task, step)?;
    }
}

impl Arrival {
    fn step(&self, db: &Connection, task: Task) -> Outcome<Step> {
        let view = self.view;
        match task {
            Task::Packs => self.compare(db),
            Task::Rows { kind, place } => self.look_at(db, kind, place),
            Task::Settling => Ok(Step {
                found: Faults::default(),
                write: Box::new(move |db| {
                    settle_conditions(db, view)?;
                    evidence::settle_files(db, view)?;
                    Ok(())
                }),
                next: Stage::Open(Task::Inputs),
            }),
            Task::Inputs => self.compare_inputs(db),
        }
    }

    /// Writes what a step made, unless somebody else has done the step meanwhile.
    fn advance(&self, db: &mut Connection, task: Task, step: Step) -> Outcome<()> {
        let mut faults = self.progress.faults.clone();
        faults.append(step.found);
        // All packs of one kind are looked at before the snapshot is turned down, so that its
        // publisher hears of all that is wrong with them.
        let goes_on = match (task, &step.next) {
            (Task::Rows { kind, .. }, Stage::Open(Task::Rows { kind: next, .. })) => kind == *next,
            (Task::Packs | Task::Rows { .. } | Task::Settling | Task::Inputs, _) => false,
        };
        let is_sound = faults.count == 0;
        let stage = if is_sound || goes_on {
            step.next
        } else {
            Stage::Broken
        };
        let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = writing
            .prepare_cached("UPDATE arrivals SET progress = ?3 WHERE view = ?1 AND progress = ?2")?
            .execute(params![
                self.view,
                Json(&self.progress),
                Json(Progress { stage, faults })
            ])?;
        if changed == 1 && is_sound {
            (step.write)(&writing)?;
        }
        writing.commit()?;
        Ok(())
    }

    fn compare(&self, db: &Connection) -> Outcome<Step> {
        let all = PackKind::PROMISED
            .into_iter()
            .map(|kind| Ok((kind, arrived(db, self.view, kind)?)))
            .collect::<rusqlite::Result<Arrived>>()?;
        Ok(Step {
            found: self.manifest.compare(&all),
            write: Box::new(|_| Ok(())),
            next: Stage::Open(Task::behind(&self.manifest, None)),
        })
    }

    fn look_at(&self, db: &Connection, kind: PackKind, place: u32) -> Outcome<Step> {
        let view = self.view;
        let Some(pack) = self.pack(db, kind, place)? else {
            // Somebody else has ended the check meanwhile. Then nothing of this step is written.
            return Ok(Step::faulty(Fault::Pack { kind, place }));
        };
        let Looked { faults, write } = match pack.rows {
            PackRows::Files(rows) => self.look_at_files(db, rows)?,
            PackRows::Packages(rows) => {
                Looked::sound(move |db| view::add_listed(db, view, kind, &rows))
            }
            PackRows::Interfaces(rows) => {
                Looked::sound(move |db| view::add_listed(db, view, kind, &rows))
            }
            PackRows::Gaps(rows) => Looked::sound(move |db| view::add_gaps(db, view, &rows)),
            PackRows::Witnesses(rows) => evidence::arriving_witnesses(db, view, rows)?,
            PackRows::Bindings(rows) => evidence::bindings(db, view, rows)?,
            PackRows::Observations(rows) => evidence::observations(db, view, rows)?,
            // Neither has a place among what was announced.
            PackRows::Facts(_) | PackRows::Texts(_) => {
                return Ok(Step::faulty(Fault::Packs { kind }));
            }
        };
        let packs = self.manifest.packs.get(&kind);
        let next = if packs.is_some_and(|packs| place + 1 < packs.packs) {
            Task::Rows {
                kind,
                place: place + 1,
            }
        } else {
            Task::behind(&self.manifest, Some(kind))
        };
        Ok(Step {
            found: faults,
            write,
            next: Stage::Open(next),
        })
    }

    fn pack(&self, db: &Connection, kind: PackKind, place: u32) -> Outcome<Option<Pack>> {
        let deflated: Option<Vec<u8>> = db
            .prepare_cached(
                "SELECT text FROM arrived WHERE view = ?1 AND kind = ?2 AND place = ?3",
            )?
            .query_row(params![self.view, kind.name(), place], |row| row.get(0))
            .optional()?;
        let Some(deflated) = deflated else {
            return Ok(None);
        };
        Ok(Some(Pack::decode(&unpack(&deflated, MOST_PACK_BYTES)?)?))
    }

    /// Looks for the facts of files, and for their texts when the snapshot has them.
    fn look_at_files(&self, db: &Connection, files: Vec<FileEntry>) -> Outcome<Looked> {
        let last: Option<(u64, String)> = db
            .prepare_cached("SELECT id, path FROM files WHERE view = ?1 ORDER BY id DESC LIMIT 1")?
            .query_row([self.view], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?;
        let mut faults = Faults::default();
        if let (Some((_, last)), Some(first)) = (&last, files.first())
            && first.path.as_str() <= last.as_str()
        {
            faults.add(Fault::Order {
                path: first.path.clone(),
            });
        }
        let mut id = last.map_or(0, |(id, _)| id);
        let mut members = Vec::with_capacity(files.len());
        let mut read = db.prepare_cached(
            "SELECT x.id, o.language, o.grammar FROM facts x JOIN outlines o ON o.facts = x.id
                WHERE x.shelf = ?1 AND x.digest = ?2",
        )?;
        for file in files {
            let facts: Option<(i64, String, String)> = read
                .query_row(params![self.shelf, Hash(file.facts)], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })
                .optional()?;
            let known = facts.as_ref().map(|(id, ..)| *id);
            if self.manifest.texts && self.lacks_text(db, &file, known)? {
                faults.add(Fault::Text {
                    path: file.path.clone(),
                    content: file.content,
                });
            }
            let Some((facts, language, grammar)) = facts else {
                faults.add(Fault::Facts {
                    path: file.path,
                    facts: file.facts,
                });
                continue;
            };
            let announced = self.manifest.inputs.grammars.get(&file.language);
            if language != file.language.as_str()
                || announced.is_none_or(|announced| announced.0 != grammar)
            {
                faults.add(Fault::Rules { path: file.path });
                continue;
            }
            id = id.saturating_add(STEP);
            let member = Member {
                id,
                stamp: String::new(),
                content: file.content,
                size: file.size,
                language: file.language,
                facts,
                lent: true,
                conditions: Vec::new(),
            };
            members.push((file.path, member));
        }
        let view = self.view;
        Ok(Looked {
            faults,
            write: Box::new(move |db| {
                for (path, member) in &members {
                    member.write(db, view, path)?;
                }
                Ok(())
            }),
        })
    }

    /// Whether the text of a file is missing that belongs to a snapshot with texts. Of a file of which only
    /// the words were read it does not: nobody asks for it, or its publisher keeps it back.
    fn lacks_text(
        &self,
        db: &Connection,
        file: &FileEntry,
        facts: Option<i64>,
    ) -> rusqlite::Result<bool> {
        if file.language == Language::text()
            || is_there(db, self.shelf, AskedKind::Texts, file.content)?
        {
            return Ok(false);
        }
        Ok(match facts {
            Some(id) => facts::get(db, id)?.unread.is_none(),
            None => true,
        })
    }

    /// Compares what the view rests on with what was announced, and how well it is covered with what was
    /// required. When all of it holds, what was kept for the check goes.
    fn compare_inputs(&self, db: &Connection) -> Outcome<Step> {
        let view = self.view;
        let mut faults = Faults::default();
        if view::inputs(db, view, &self.manifest.inputs.repository)? != self.manifest.inputs {
            faults.add(Fault::Inputs);
        }
        let coverage = view::coverage(db, view)?;
        for (language, files) in self.requirements.unmet(&coverage) {
            faults.add(Fault::Coverage { language, files });
        }
        let (files, bytes) = db.query_row(
            "SELECT count(*), coalesce(sum(size), 0) FROM files WHERE view = ?1",
            [view],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(Step {
            found: faults,
            write: Box::new(move |db| {
                db.execute("DELETE FROM arrived WHERE view = ?1", [view])?;
                db.execute("DELETE FROM parts WHERE view = ?1", [view])?;
                // From here on the files of the view hold their facts.
                db.execute(
                    "DELETE FROM named WHERE view = ?1 AND kind = ?2",
                    params![view, name_of(AskedKind::Facts)],
                )?;
                Ok(())
            }),
            next: Stage::Whole(Measure {
                files,
                bytes,
                coverage,
            }),
        })
    }
}
