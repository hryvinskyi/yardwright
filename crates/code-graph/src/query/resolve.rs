use super::{COLUMNS, Edge, SELECT, Symbol, Walk};
use crate::Result;
use rusqlite::{Connection, Row, params};
use std::collections::BTreeMap;

struct Use {
    id: i64,
    name: String,
    owner: String,
    kind: String,
    line: usize,
    col: usize,
    start: usize,
    end: usize,
}

const USE: &str = "r.id,r.name,r.owner,r.kind,r.line,r.col,r.start,r.end";

impl Use {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Self::at(row, 0)
    }
    fn at(row: &Row<'_>, offset: usize) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(offset)?,
            name: row.get(offset + 1)?,
            owner: row.get(offset + 2)?,
            kind: row.get(offset + 3)?,
            line: row.get(offset + 4)?,
            col: row.get(offset + 5)?,
            start: row.get(offset + 6)?,
            end: row.get(offset + 7)?,
        })
    }

    fn accepts(&self, kind: &str) -> bool {
        match self.kind.as_str() {
            "calls" => matches!(kind, "method" | "function" | "class" | "constant"),
            "field" => kind == "field",
            "constructs" | "type" => {
                matches!(kind, "class" | "enum" | "type" | "interface" | "trait")
            }
            "implements" => matches!(kind, "method" | "trait" | "interface" | "class"),
            _ => kind != "impl",
        }
    }

    fn edge(&self, from: i64, to: i64, distance: usize, evidence: &str) -> Edge {
        let kind = match self.kind.as_str() {
            "calls" if evidence != "scip" => "may_call",
            "field" => "references",
            kind => kind,
        };
        Edge {
            from,
            to,
            kind: kind.into(),
            evidence: evidence.into(),
            distance,
            line: self.line,
            column: self.col,
            start: self.start,
            end: self.end,
        }
    }

    fn evidence(&self, semantic: bool, ambiguous: bool) -> &'static str {
        if ambiguous {
            "ambiguous"
        } else if semantic {
            "scip"
        } else if self.owner == "?" {
            "unknown_receiver"
        } else if !self.owner.is_empty() {
            "receiver_hint"
        } else {
            "syntax"
        }
    }
}

fn candidates(
    db: &Connection,
    slot: &str,
    lang: &str,
    site: &Use,
    limit: usize,
) -> Result<(Vec<Symbol>, bool)> {
    let sql = format!(
        "{SELECT} JOIN bindings b ON b.target=s.id AND b.slot=m.slot
        WHERE m.slot=? AND b.reference=? GROUP BY s.id LIMIT ?"
    );
    let bound = db
        .prepare_cached(&sql)?
        .query_map(params![slot, site.id, limit], Symbol::read)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if !bound.is_empty() {
        return Ok((bound, true));
    }
    let sql = format!(
        "{SELECT} WHERE s.name=? AND (s.owner=? OR (?='?' AND s.owner!=''))
        AND m.slot=? AND f.language=?"
    );
    let mut statement = db.prepare_cached(&sql)?;
    let mut rows = statement.query(params![site.name, site.owner, site.owner, slot, lang])?;
    let mut result = Vec::new();
    while let Some(row) = rows.next()? {
        if site.accepts(row.get_ref(5)?.as_str().map_err(|_| crate::Error::Query)?) {
            result.push(Symbol::read(row)?);
            if result.len() == limit {
                break;
            }
        }
    }
    Ok((result, false))
}

pub(super) fn position(
    db: &Connection,
    slot: &str,
    path: &str,
    line: usize,
    col: usize,
    limit: usize,
) -> Result<(Vec<Symbol>, bool)> {
    let sql = format!(
        "{SELECT} WHERE m.slot=? AND f.path=? AND s.line=? AND s.col<=? AND s.col+s.end-s.start>?"
    );
    let mut roots = db
        .prepare_cached(&sql)?
        .query_map(params![slot, path, line, col, col], Symbol::read)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if roots.is_empty() {
        let sql=format!("SELECT {USE}, f.language FROM members m JOIN files f ON f.id=m.file JOIN symbols s ON s.file=f.id JOIN refs r ON r.source=s.id
            WHERE m.slot=? AND m.path=? AND r.line=? AND r.col<=? AND r.col+r.end-r.start>? LIMIT 8");
        let mut stmt = db.prepare_cached(&sql)?;
        let refs = stmt.query_map(params![slot, path, line, col, col], |r| {
            Ok((Use::read(r)?, r.get::<_, String>(8)?))
        })?;
        for site in refs {
            let (site, lang) = site?;
            let (matches, _) = candidates(db, slot, &lang, &site, limit + 1)?;
            roots.extend(matches);
        }
        roots.sort_by_key(|s| s.id);
        roots.dedup_by_key(|s| s.id);
    }
    let ambiguous = roots.len() > 1;
    Ok((roots, ambiguous))
}

impl Walk<'_> {
    pub(super) fn incoming(&mut self, node: &Symbol, distance: usize) -> Result<()> {
        if node.kind == "file" || node.kind == "impl" {
            return Ok(());
        }
        let mut counts = BTreeMap::new();
        // Keep semantic aliases (different spellings) and discard syntactic candidates
        // whenever an indexer resolved this particular occurrence.
        let sql = format!(
            "WITH matches(id,bound) AS (
           SELECT DISTINCT reference,1 FROM bindings WHERE slot=?1 AND target=?2
           UNION ALL
           SELECT r.id,0 FROM refs r WHERE r.name=?3 AND (r.owner=?4 OR (r.owner='?' AND ?4!=''))
           AND NOT EXISTS (SELECT 1 FROM bindings b WHERE b.slot=?1 AND b.reference=r.id))
           SELECT {COLUMNS},{USE},x.bound FROM matches x
           JOIN refs r ON r.id=x.id JOIN symbols s ON s.id=r.source
           JOIN files f ON f.id=s.file JOIN members m ON m.file=s.file
           WHERE m.slot=?1 AND (x.bound=1 OR f.language=?5)
           ORDER BY x.bound DESC,r.owner='?',r.kind!='implements',s.test,f.path,r.start LIMIT ?6"
        );
        let mut stmt = self.db.prepare_cached(&sql)?;
        let cap = self.limits.limit * 2 + 1;
        let mut rows = stmt.query(params![
            self.slot,
            node.id,
            node.name,
            node.owner,
            node.language,
            cap
        ])?;
        let mut n = 0;
        while let Some(row) = rows.next()? {
            n += 1;
            if self.full() || n == cap {
                self.result.truncated = true;
                break;
            }
            let source = Symbol::read(row)?;
            let site = Use::at(row, 13)?;
            let semantic = row.get::<_, bool>(21)?;
            if !semantic && !site.accepts(&node.kind) {
                continue;
            }
            let key = (
                site.owner.clone(),
                site.kind.clone(),
                if semantic { site.id } else { 0 },
            );
            let ambiguous = if let Some(&known) = counts.get(&key) {
                known
            } else {
                let multiple = candidates(self.db, self.slot, &source.language, &site, 3)?
                    .0
                    .len()
                    > 1;
                counts.insert(key, multiple);
                multiple
            };
            let evidence = site.evidence(semantic, ambiguous);
            let edge = site.edge(source.id, node.id, distance, evidence);
            self.connect(source, edge, !ambiguous && (site.owner != "?" || semantic));
        }
        Ok(())
    }

    pub(super) fn outgoing(&mut self, node: &Symbol, distance: usize) -> Result<()> {
        let sql = format!(
            "SELECT {USE} FROM refs r WHERE r.source=? ORDER BY CASE r.kind WHEN 'implements' THEN 0 WHEN 'calls' THEN 1 ELSE 2 END,r.start LIMIT ?"
        );
        let mut stmt = self.db.prepare_cached(&sql)?;
        let cap = self.limits.limit * 3 + 1;
        let rows = stmt.query_map(params![node.id, cap], Use::read)?;
        for (i, row) in rows.enumerate() {
            if self.full() || i + 1 == cap {
                self.result.truncated = true;
                break;
            }
            let site = row?;
            let (targets, semantic) = candidates(self.db, self.slot, &node.language, &site, 6)?;
            if targets.is_empty() || (!semantic && site.owner == "?") || targets.len() > 5 {
                self.result.unresolved += 1;
                continue;
            }
            let evidence = site.evidence(semantic, targets.len() > 1);
            for target in targets {
                if self.full() {
                    break;
                }
                let edge = site.edge(node.id, target.id, distance, evidence);
                self.connect(target, edge, false);
            }
        }
        Ok(())
    }
}
