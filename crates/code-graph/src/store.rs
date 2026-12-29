//! Single-transaction publication. WAL readers retain their view until the query finishes.
//! Only the manifest is proportional to the checkout. Parsing, hashing and inserts stream by file.
use crate::syntax::{Facts, Parsers};
use crate::{Census, Error, Graph, Result, View};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::time::Duration;

#[derive(Debug, Clone, Default, Serialize)]
pub struct Coverage {
    pub files: usize,
    pub symbols: usize,
    pub links: usize,
    pub incomplete: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Index {
    pub revision: String,
    pub snapshot: String,
    pub generation: String,
    pub languages: BTreeMap<String, Coverage>,
    pub unsupported: usize,
    pub excluded: usize,
    pub parsed: usize,
    pub reused: usize,
    pub removed: usize,
    pub storage_bytes: u64,
    pub issues: BTreeMap<String, String>,
    pub semantic: Vec<crate::scip::Artifact>,
}

#[derive(Debug, Serialize)]
pub struct Status {
    pub requested: Census,
    pub indexed: Option<Index>,
    pub current: bool,
    pub cache: std::path::PathBuf,
}

fn publish_facts(
    db: &Connection,
    path: &str,
    lang: &str,
    digest: &[u8],
    facts: Facts,
) -> Result<i64> {
    let file:i64=db.prepare_cached("INSERT INTO files(path,language,digest,issue,symbols,links) VALUES (?,?,?,?,?,?)
        ON CONFLICT(path,digest) DO UPDATE SET issue=excluded.issue,symbols=excluded.symbols,links=excluded.links RETURNING id")?
        .query_row(params![path,lang,digest,facts.issue,facts.defs.len().saturating_sub(1),facts.links.len()],|r|r.get(0))?;
    let mut ids = Vec::with_capacity(facts.defs.len());
    let mut decl=db.prepare_cached("INSERT INTO symbols(file,name,owner,kind,test,line,col,start,end,lo,hi,signature,body) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?)")?;
    for d in facts.defs {
        decl.execute(params![
            file,
            d.name,
            d.owner,
            d.kind,
            d.test,
            d.site.line,
            d.site.column,
            d.site.start,
            d.site.end,
            d.span.0,
            d.span.1,
            d.signature,
            d.body
        ])?;
        ids.push(db.last_insert_rowid());
    }
    let mut edge = db.prepare_cached(
        "INSERT INTO refs(source,name,owner,kind,line,col,start,end) VALUES(?,?,?,?,?,?,?,?)",
    )?;
    for r in facts.links {
        edge.execute(params![
            ids[r.source],
            r.name,
            r.owner,
            r.kind,
            r.site.line,
            r.site.column,
            r.site.start,
            r.site.end
        ])?;
    }
    Ok(file)
}

impl Graph {
    pub(crate) fn connection(&self) -> Result<Connection> {
        let dir = self.path.parent().ok_or(Error::Git)?;
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true).create(dir)?;
        if dir.is_symlink() || self.path.is_symlink() {
            return Err(Error::Git);
        }
        let db = Connection::open(&self.path)?;
        db.busy_timeout(Duration::from_secs(30))?;
        db.execute_batch(include_str!("schema.sql"))?;
        Ok(db)
    }

    pub fn status(&self, view: &View) -> Result<Status> {
        let requested = self.census(view)?;
        let indexed = if self.path.is_file() {
            let mut db = self.connection()?;
            let tx = db.transaction()?;
            stats(&tx, view.slot())?
        } else {
            None
        };
        let current = indexed
            .as_ref()
            .is_some_and(|v| v.snapshot == requested.snapshot);
        Ok(Status {
            requested,
            indexed,
            current,
            cache: self.path.clone(),
        })
    }

    /// Keep a current view and release disk pages held by all other cached revisions.
    pub fn prune(&self, view: &View) -> Result<Index> {
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let slot = view.slot();
        let mut index = self.prepare(&tx, view, slot, false)?;
        tx.execute("DELETE FROM artifacts WHERE slot!=?", [slot])?;
        tx.execute("DELETE FROM members WHERE slot!=?", [slot])?;
        tx.execute("DELETE FROM versions WHERE slot!=?", [slot])?;
        tx.execute(
            "DELETE FROM files WHERE NOT EXISTS (SELECT 1 FROM members WHERE file=files.id)",
            [],
        )?;
        tx.commit()?;
        db.execute_batch("VACUUM")?;
        index.storage_bytes = storage_bytes(&db)?;
        Ok(index)
    }

    pub fn index(&self, view: &View, rebuild: bool) -> Result<Index> {
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = self.prepare(&tx, view, view.slot(), rebuild)?;
        tx.commit()?;
        Ok(result)
    }

    pub(crate) fn prepare(
        &self,
        db: &Connection,
        view: &View,
        slot: &str,
        rebuild: bool,
    ) -> Result<Index> {
        let previous = if rebuild { None } else { stats(db, slot)? };
        // The commit fixes the complete file tree. A hit needs no listing or blob reads.
        if let View::Revision(spec) = view
            && let Some(old) = previous.as_ref()
            && self.repo.revision(spec)? == old.revision
        {
            return Ok(old.clone());
        }
        let census = self.census(view)?;
        if let Some(old) = previous
            && old.snapshot == census.snapshot
        {
            return Ok(old);
        }
        db.execute("DELETE FROM artifacts WHERE slot=?", [slot])?;
        let mut current = db
            .prepare("SELECT path,stamp FROM members WHERE slot=?")?
            .query_map([slot], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<BTreeMap<_, _>>>()?;
        let mut parsers = Parsers::default();
        let mut batch = None;
        let mut parsed = 0;
        let mut lookup = db.prepare_cached("SELECT id FROM files WHERE path=? AND digest=?")?;
        let mut membership = db.prepare_cached(
            "INSERT OR REPLACE INTO members(slot,path,stamp,file) VALUES(?,?,?,?)",
        )?;
        for (path, entry) in &census.files {
            let stamp = entry.src.stamp();
            if let Some(old) = current.remove(path)
                && old == stamp
                && !rebuild
            {
                continue;
            }
            let contents = self.repo.read(&entry.src, path, &mut batch)?;
            let digest = Sha256::digest(contents.as_deref().unwrap_or_default());
            let fingerprint = if contents.is_some() {
                digest.as_slice()
            } else {
                stamp.as_bytes()
            };
            let cached: Option<i64> = lookup
                .query_row(params![path, fingerprint], |r| r.get(0))
                .optional()?;
            let file = if let Some(id) = cached
                && !rebuild
            {
                id
            } else {
                let facts = if let Some(text) = contents {
                    parsed += 1;
                    parsers.parse(entry.lang, path, &text)?
                } else {
                    Facts {
                        issue: Some("too_large"),
                        ..Facts::default()
                    }
                };
                if let Some(id) = cached {
                    db.execute("DELETE FROM artifacts WHERE slot IN (SELECT slot FROM members WHERE file=?)",[id])?;
                    db.execute("DELETE FROM symbols WHERE file=?", [id])?;
                }
                publish_facts(db, path, entry.lang.name(), fingerprint, facts)?
            };
            membership.execute(params![slot, path, stamp, file])?;
        }
        let removed = current.len();
        let mut discard = db.prepare_cached("DELETE FROM members WHERE slot=? AND path=?")?;
        for path in current.into_keys() {
            discard.execute([slot, &path])?;
        }
        let unchanged = match view {
            View::Revision(spec) => self.repo.revision(spec)? == census.revision,
            View::Working | View::Staged => self.census(view)? == census,
        };
        if !unchanged {
            return Err(Error::Moved);
        }
        db.execute(
            "DELETE FROM files WHERE NOT EXISTS (SELECT 1 FROM members WHERE file=files.id)",
            [],
        )?;
        db.execute("INSERT OR REPLACE INTO versions(slot,revision,snapshot,unsupported,excluded) VALUES(?,?,?,?,?)",
            params![slot,census.revision,census.snapshot,census.unsupported,census.excluded])?;
        let mut result = stats(db, slot)?.ok_or(Error::Moved)?;
        result.parsed = parsed;
        result.reused = census.files.len().saturating_sub(parsed);
        result.removed = removed;
        Ok(result)
    }
}

fn storage_bytes(db: &Connection) -> Result<u64> {
    Ok(db.query_row(
        "SELECT page_size*page_count FROM pragma_page_size,pragma_page_count",
        [],
        |row| row.get(0),
    )?)
}

fn stats(db: &Connection, slot: &str) -> Result<Option<Index>> {
    let Some((revision, snapshot, unsupported, excluded)) = db
        .query_row(
            "SELECT revision,snapshot,unsupported,excluded FROM versions WHERE slot=?",
            [slot],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let languages = db
        .prepare(
            "SELECT f.language,count(*),sum(f.symbols),sum(f.links),count(f.issue)
        FROM members m JOIN files f ON f.id=m.file WHERE m.slot=? GROUP BY f.language",
        )?
        .query_map([slot], |r| {
            Ok((
                r.get(0)?,
                Coverage {
                    files: r.get(1)?,
                    symbols: r.get(2)?,
                    links: r.get(3)?,
                    incomplete: r.get(4)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<BTreeMap<String, Coverage>>>()?;
    let reused = languages.values().map(|c| c.files).sum();
    let issues=db.prepare("SELECT f.path,f.issue FROM members m JOIN files f ON f.id=m.file WHERE m.slot=? AND f.issue IS NOT NULL ORDER BY f.path LIMIT 10")?
        .query_map([slot],|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<BTreeMap<_,_>>>()?;
    let storage_bytes = storage_bytes(db)?;
    Ok(Some(Index {
        revision,
        snapshot,
        generation: slot.into(),
        languages,
        parsed: 0,
        reused,
        removed: 0,
        storage_bytes,
        issues,
        semantic: crate::scip::artifacts(db, slot)?,
        excluded,
        unsupported,
    }))
}
