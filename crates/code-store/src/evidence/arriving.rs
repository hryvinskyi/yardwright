//! Evidence that arrives with a snapshot. Unlike what a machine is told, each end of it has to be in
//! the view.

use std::collections::{BTreeMap, HashMap};

use rusqlite::{Connection, OptionalExtension, params};
use yw_code_model::digest::Digest;
use yw_code_model::names::RelativePath;
use yw_code_model::publication::{BindingRow, FactsEnd, Fault, Faults, ObservationRow, WitnessRow};
use yw_code_model::reader::{BindingSource, BindingTarget};
use yw_code_model::snapshot::Revision;

use super::{BoundFiles, name, write_pairs};
use crate::codec::{Hash, Json, digest, json, text};

/// Finds the ends of evidence in a view.
pub(crate) struct Ends<'db> {
    db: &'db Connection,
    view: i64,
    /// The ids of the facts of files, none for a file that the view does not have with them.
    files: HashMap<(RelativePath, Digest), Option<i64>>,
}

impl<'db> Ends<'db> {
    pub(crate) fn new(db: &'db Connection, view: i64) -> Self {
        Self {
            db,
            view,
            files: HashMap::new(),
        }
    }

    /// The id of the facts of a file; none when the view has the file with other facts or not at all.
    fn facts(&mut self, path: &RelativePath, facts: Digest) -> rusqlite::Result<Option<i64>> {
        let key = (path.clone(), facts);
        if let Some(found) = self.files.get(&key) {
            return Ok(*found);
        }
        let found = self
            .db
            .prepare_cached(
                "SELECT f.facts FROM files f JOIN facts x ON x.id = f.facts
                    WHERE f.view = ?1 AND f.path = ?2 AND x.digest = ?3",
            )?
            .query_row(params![self.view, path.as_str(), Hash(facts)], |row| {
                row.get(0)
            })
            .optional()?;
        self.files.insert(key, found);
        Ok(found)
    }

    fn is_reference(&mut self, end: &FactsEnd) -> rusqlite::Result<bool> {
        self.is_there(end, "SELECT 1 FROM outlines WHERE facts = ?1 AND ?2 < refs")
    }

    fn is_declaration(&mut self, end: &FactsEnd) -> rusqlite::Result<bool> {
        self.is_there(
            end,
            "SELECT 1 FROM declarations WHERE facts = ?1 AND local = ?2",
        )
    }

    fn is_there(&mut self, end: &FactsEnd, statement: &str) -> rusqlite::Result<bool> {
        let Some(facts) = self.facts(&end.path, end.facts)? else {
            return Ok(false);
        };
        self.db
            .prepare_cached(statement)?
            .exists(params![facts, end.local.0])
    }
}

/// What a transaction is to write that others wait for.
pub(crate) type Writing = Box<dyn FnOnce(&Connection) -> rusqlite::Result<()>>;

/// What was found of the rows of a pack, and what writes them when nothing was.
pub(crate) struct Looked {
    pub(crate) faults: Faults,
    pub(crate) write: Writing,
}

impl Looked {
    /// Rows in which nothing can be wrong.
    pub(crate) fn sound(write: impl FnOnce(&Connection) -> rusqlite::Result<()> + 'static) -> Self {
        Self {
            faults: Faults::default(),
            write: Box::new(write),
        }
    }
}

/// Those who are known to have spoken of a view, by their names.
type Known = BTreeMap<String, (BindingSource, Revision)>;

fn known(db: &Connection, view: i64) -> rusqlite::Result<Known> {
    db.prepare_cached("SELECT name, source, revision FROM witnesses WHERE view = ?1")?
        .query_map([view], |row| {
            Ok((row.get(0)?, (json(row, 1)?, text(row, 2)?)))
        })?
        .collect()
}

/// Looks at rows of witnesses, of which one that covers many files has several.
pub(crate) fn witnesses(
    db: &Connection,
    view: i64,
    rows: Vec<WitnessRow>,
) -> rusqlite::Result<Looked> {
    let mut known = known(db, view)?;
    let mut ends = Ends::new(db, view);
    let mut faults = Faults::default();
    for row in &rows {
        let said = known
            .entry(name(&row.source))
            .or_insert_with(|| (row.source.clone(), row.revision.clone()));
        if (&said.0, &said.1) != (&row.source, &row.revision) {
            faults.add(Fault::Witness {
                source: row.source.clone(),
            });
        }
        for file in &row.files {
            if ends.facts(&file.path, file.facts)?.is_none() {
                faults.add(Fault::Covered {
                    path: file.path.clone(),
                });
            }
        }
    }
    let write = move |db: &Connection| {
        let mut files = BoundFiles::new(db, view);
        let mut make = db.prepare_cached(
            "INSERT OR IGNORE INTO witnesses (view, name, source, revision) VALUES (?1, ?2, ?3, ?4)",
        )?;
        let mut find =
            db.prepare_cached("SELECT id FROM witnesses WHERE view = ?1 AND name = ?2")?;
        let mut cover = db.prepare_cached("INSERT OR IGNORE INTO covered VALUES (?1, ?2)")?;
        for row in &rows {
            let name = name(&row.source);
            make.execute(params![
                view,
                name,
                Json(&row.source),
                row.revision.as_str()
            ])?;
            let witness = find.query_row(params![view, name], |row| row.get(0))?;
            for file in &row.files {
                cover.execute([witness, files.id(&file.path, file.facts)?])?;
            }
        }
        Ok(())
    };
    Ok(Looked {
        faults,
        write: Box::new(write),
    })
}

/// Looks at bindings of witnesses that are there.
pub(crate) fn bindings(
    db: &Connection,
    view: i64,
    rows: Vec<BindingRow>,
) -> rusqlite::Result<Looked> {
    let known = known(db, view)?;
    let mut ends = Ends::new(db, view);
    let mut faults = Faults::default();
    for row in &rows {
        let said = known.get(&name(&row.source));
        if said.is_none_or(|(source, revision)| (source, revision) != (&row.source, &row.revision))
        {
            faults.add(Fault::Witness {
                source: row.source.clone(),
            });
        }
        if !ends.is_reference(&row.reference)? {
            faults.add(Fault::Reference {
                end: row.reference.clone(),
            });
        }
        match &row.target {
            BindingTarget::Here(target) => {
                if !ends.is_declaration(target)? {
                    faults.add(Fault::Declaration {
                        end: target.clone(),
                    });
                }
            }
            // Where it leads is not in the repository, and nothing here can tell of it.
            BindingTarget::Outside(_) => {}
        }
    }
    let write = move |db: &Connection| {
        let ids = db
            .prepare_cached("SELECT name, id FROM witnesses WHERE view = ?1")?
            .query_map([view], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<BTreeMap<String, i64>>>()?;
        let pairs = rows.iter().filter_map(|row| {
            let witness = ids.get(&name(&row.source))?;
            Some((*witness, &row.reference, &row.target))
        });
        write_pairs(db, view, &mut BoundFiles::new(db, view), pairs)
    };
    Ok(Looked {
        faults,
        write: Box::new(write),
    })
}

/// Looks at what reports saw.
pub(crate) fn observations(
    db: &Connection,
    view: i64,
    rows: Vec<ObservationRow>,
) -> rusqlite::Result<Looked> {
    let mut known = db
        .prepare_cached("SELECT digest, revision FROM reports WHERE view = ?1")?
        .query_map([view], |row| Ok((digest(row, 0)?, text(row, 1)?)))?
        .collect::<rusqlite::Result<BTreeMap<Digest, Revision>>>()?;
    let mut ends = Ends::new(db, view);
    let mut faults = Faults::default();
    for row in &rows {
        let revision = known
            .entry(row.report)
            .or_insert_with(|| row.revision.clone());
        if *revision != row.revision {
            faults.add(Fault::Report { report: row.report });
        }
        if !ends.is_declaration(&row.target)? {
            faults.add(Fault::Declaration {
                end: row.target.clone(),
            });
        }
    }
    let write = move |db: &Connection| {
        let mut files = BoundFiles::new(db, view);
        let mut make = db.prepare_cached(
            "INSERT OR IGNORE INTO reports (view, digest, revision) VALUES (?1, ?2, ?3)",
        )?;
        let mut add = db.prepare_cached(
            "INSERT INTO observations
                SELECT p.id, ?3, ?4, (SELECT coalesce(max(place) + 1, 0) FROM observations
                        WHERE report = p.id AND target_file = ?3 AND target = ?4), ?5, ?6
                FROM reports p WHERE p.view = ?1 AND p.digest = ?2",
        )?;
        for row in &rows {
            let report = Hash(row.report);
            make.execute(params![view, report, row.revision.as_str()])?;
            add.execute(params![
                view,
                report,
                files.id(&row.target.path, row.target.facts)?,
                row.target.local.0,
                row.test,
                Json(row.result)
            ])?;
        }
        Ok(())
    };
    Ok(Looked {
        faults,
        write: Box::new(write),
    })
}
