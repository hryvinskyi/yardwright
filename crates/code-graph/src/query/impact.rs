use super::{Limits, Neighborhood, Symbol, Walk};
use crate::{Graph, Index, Result, View};
use rusqlite::{Connection, TransactionBehavior};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct Change {
    pub kind: &'static str,
    pub before: Option<i64>,
    pub after: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct Impact {
    pub base: Index,
    pub current: Index,
    pub changes: Vec<Change>,
    pub before: Neighborhood,
    pub after: Neighborhood,
    pub truncated: bool,
    pub changed_files: usize,
}

#[derive(Debug)]
struct Version {
    symbol: Symbol,
    signature: Vec<u8>,
    body: Vec<u8>,
}

// Match overloads in source order within a path. Apply the result limit only after
// comparing both sides so a late counterpart cannot turn an edit into a deletion.
type Key = (String, String, String, usize);
fn versions(db: &Connection, slot: &str, path: &str) -> Result<BTreeMap<Key, Version>> {
    let mut defs = BTreeMap::new();
    let sql = format!(
        "SELECT {},s.signature,s.body FROM members m JOIN files f ON f.id=m.file
        JOIN symbols s ON s.file=m.file WHERE m.slot=? AND m.path=? ORDER BY s.start",
        super::COLUMNS
    );
    let mut stmt = db.prepare_cached(&sql)?;
    let mut counts = BTreeMap::new();
    let rows = stmt.query_map([slot, path], |row| {
        Ok(Version {
            symbol: Symbol::read(row)?,
            signature: row.get(13)?,
            body: row.get(14)?,
        })
    })?;
    for row in rows {
        let v = row?;
        let s = &v.symbol;
        let ordinal = counts
            .entry((s.owner.clone(), s.name.clone(), s.kind.clone()))
            .or_insert(0);
        defs.insert(
            (s.owner.clone(), s.name.clone(), s.kind.clone(), *ordinal),
            v,
        );
        *ordinal += 1;
    }
    Ok(defs)
}

type Difference = (Option<Symbol>, Option<Symbol>, &'static str);
fn changed(db: &Connection, path: &str, slot: &str) -> Result<Vec<Difference>> {
    let old = versions(db, "base", path)?;
    let mut new = versions(db, slot, path)?;
    let mut changes = Vec::new();
    for (key, was) in old {
        if let Some(now) = new.remove(&key) {
            let kind = if now.signature != was.signature {
                "signature"
            } else if now.body != was.body {
                "body"
            } else if now.symbol.test != was.symbol.test {
                "test_scope"
            } else {
                continue;
            };
            changes.push((Some(was.symbol), Some(now.symbol), kind));
        } else {
            changes.push((Some(was.symbol), None, "removed"));
        }
    }
    for added in new.into_values() {
        changes.push((None, Some(added.symbol), "added"));
    }
    if changes.len() > 1 {
        changes.retain(|(was, now, _)| {
            was.as_ref()
                .or(now.as_ref())
                .is_none_or(|s| s.kind != "file")
        });
    }
    changes.sort_by_key(|(was, now, _)| was.as_ref().or(now.as_ref()).map(|s| s.start));
    Ok(changes)
}

impl Graph {
    pub fn impact(&self, base: &str, view: &View, limits: Limits) -> Result<Impact> {
        let limits = limits.bounded();
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let base_spec = base;
        let slot = view.slot();
        let mut base = self.prepare(&tx, &View::Revision(base.to_owned()), "base", false)?;
        // Preserve the imported evidence for the old commit even when the new view
        // replaces the revision slot in this transaction.
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM versions WHERE slot='revision' AND snapshot=?)",
            [&base.snapshot],
            |r| r.get::<_, bool>(0),
        )? {
            tx.execute("DELETE FROM artifacts WHERE slot='base'", [])?;
            tx.execute("INSERT INTO artifacts SELECT 'base',build,indexer,digest,documents,occurrences FROM artifacts WHERE slot='revision'",[])?;
            tx.execute("INSERT INTO bindings SELECT 'base',build,reference,target FROM bindings WHERE slot='revision'",[])?;
            base.semantic = crate::scip::artifacts(&tx, "base")?;
        }
        let current = self.prepare(&tx, view, slot, false)?;
        if self.repo.revision(base_spec)? != base.revision {
            return Err(crate::Error::Moved);
        }
        let paths = tx
            .prepare(
                "SELECT path FROM members WHERE slot IN ('base',?) GROUP BY path
            HAVING count(*)=1 OR min(file)!=max(file) ORDER BY path",
            )?
            .query_map([slot], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let changed_files = paths.len();
        let mut before = Vec::new();
        let mut after = Vec::new();
        let mut changes = Vec::new();
        let mut truncated = false;
        'paths: for path in paths {
            for (was, now, kind) in changed(&tx, &path, slot)? {
                if changes.len() == limits.limit {
                    truncated = true;
                    break 'paths;
                }
                changes.push(Change {
                    kind,
                    before: was.as_ref().map(|s| s.id),
                    after: now.as_ref().map(|s| s.id),
                });
                before.extend(was);
                after.extend(now);
            }
        }
        let before = Walk::new(&tx, "base", limits).traverse(before, false)?;
        let after = Walk::new(&tx, slot, limits).traverse(after, false)?;
        truncated |= before.truncated || after.truncated;
        tx.commit()?;
        Ok(Impact {
            base,
            current,
            changes,
            before,
            after,
            truncated,
            changed_files,
        })
    }
}
