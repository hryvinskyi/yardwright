//! Resolve references inside a single manifest. Adjacent nodes are read on demand in BFS order.
mod impact;
mod resolve;
use crate::{Error, Graph, Index, Result, View};
pub use impact::{Change, Impact};
use rusqlite::{Connection, Row, TransactionBehavior, params};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub depth: usize,
    pub limit: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            depth: 2,
            limit: 40,
        }
    }
}
impl Limits {
    fn bounded(self) -> Self {
        Self {
            depth: self.depth.min(8),
            limit: self.limit.clamp(1, 200),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Symbol {
    pub id: i64,
    pub path: String,
    pub language: String,
    pub owner: String,
    pub name: String,
    pub kind: String,
    pub test: bool,
    pub line: usize,
    pub column: usize,
    pub start: usize,
    pub end: usize,
    pub span: [usize; 2],
}

impl Symbol {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            path: row.get(1)?,
            language: row.get(2)?,
            owner: row.get(3)?,
            name: row.get(4)?,
            kind: row.get(5)?,
            test: row.get(6)?,
            line: row.get(7)?,
            column: row.get(8)?,
            start: row.get(9)?,
            end: row.get(10)?,
            span: [row.get(11)?, row.get(12)?],
        })
    }
    pub fn qualified(&self) -> String {
        if self.owner.is_empty() {
            self.name.clone()
        } else {
            format!("{}::{}", self.owner, self.name)
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Edge {
    pub from: i64,
    pub to: i64,
    pub kind: String,
    pub evidence: String,
    pub distance: usize,
    pub line: usize,
    pub column: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Default, Serialize)]
pub struct Neighborhood {
    pub roots: Vec<i64>,
    pub nodes: BTreeMap<i64, Symbol>,
    pub edges: Vec<Edge>,
    pub unresolved: usize,
    pub truncated: bool,
    pub ambiguous: bool,
}

#[derive(Debug, Serialize)]
pub struct Exploration {
    pub index: Index,
    pub result: Neighborhood,
}

/// The three forms of a query are a declaration, a spelling inside a sentence, and a byte position.
fn locate(db: &Connection, slot: &str, query: &str, limit: usize) -> Result<(Vec<Symbol>, bool)> {
    if query.is_empty() || query.len() > 2048 {
        return Err(Error::Query);
    }
    if let Some((prefix, column)) = query.rsplit_once(':')
        && let Ok(col) = column.parse::<usize>()
        && let Some((path, line)) = prefix.rsplit_once(':')
        && let Ok(line) = line.parse::<usize>()
    {
        return resolve::position(db, slot, path, line, col, limit);
    }
    let requested_call = query.ends_with("()");
    let prefix = query.ends_with('*') && !query.contains(char::is_whitespace);
    let mut keys: Vec<_> = query
        .split(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | ':' | '.' | '\\' | '$')))
        .map(|w| w.trim_matches([':', '.', '\\', '$']))
        .filter(|s| !s.is_empty())
        .take(64)
        .collect();
    if keys.is_empty() {
        return Err(Error::Query);
    }
    keys.sort_by_key(|s| (!s.contains([':', '.', '\\']), std::cmp::Reverse(s.len())));
    keys.dedup();
    let mut roots = BTreeMap::new();
    let mut ambiguous = false;
    let mut qualified_match = false;
    for key in keys {
        let mut names = key.rsplit([':', '.', '\\']).filter(|s| !s.is_empty());
        let Some(name) = names.next() else { continue };
        let owner = names.next();
        if owner.is_none() && !roots.is_empty() && qualified_match {
            break;
        }
        let (comparison, word) = if prefix {
            ("GLOB", format!("{name}*"))
        } else {
            ("=", name.to_owned())
        };
        let sql=format!("{SELECT} WHERE m.slot=?1 AND s.name {comparison} ?2 AND (?3 IS NULL OR s.owner=?3) AND (?5=0 OR s.kind IN ('function','method'))
            ORDER BY s.test,s.name,f.path,s.start LIMIT ?4");
        let matches = db
            .prepare_cached(&sql)?
            .query_map(
                params![slot, word, owner, limit + 1, requested_call],
                Symbol::read,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if matches.is_empty() {
            continue;
        }
        qualified_match |= owner.is_some();
        ambiguous |= matches.len() > 1;
        for symbol in matches {
            roots.insert(symbol.id, symbol);
        }
        // Once a qualified spelling matches, keep the other qualified names but skip prose.
        if roots.len() > limit {
            break;
        }
    }
    let mut result: Vec<_> = roots.into_values().collect();
    result.sort_by(|a, b| (a.test, &a.path, a.start).cmp(&(b.test, &b.path, b.start)));
    Ok((result, ambiguous))
}

const COLUMNS: &str =
    "s.id,f.path,f.language,s.owner,s.name,s.kind,s.test,s.line,s.col,s.start,s.end,s.lo,s.hi";
const SELECT:&str="SELECT s.id,f.path,f.language,s.owner,s.name,s.kind,s.test,s.line,s.col,s.start,s.end,s.lo,s.hi
    FROM symbols s JOIN files f ON f.id=s.file JOIN members m ON m.file=s.file";

struct Walk<'a> {
    db: &'a Connection,
    slot: &'a str,
    limits: Limits,
    deadline: Instant,
    seen: BTreeSet<(i64, i64, usize, String)>,
    queued: BTreeSet<i64>,
    todo: VecDeque<(i64, usize)>,
    result: Neighborhood,
}

impl<'a> Walk<'a> {
    fn new(db: &'a Connection, slot: &'a str, limits: Limits) -> Self {
        Self {
            db,
            slot,
            limits,
            deadline: Instant::now() + Duration::from_secs(3),
            seen: BTreeSet::new(),
            queued: BTreeSet::new(),
            todo: VecDeque::new(),
            result: Neighborhood::default(),
        }
    }

    fn traverse(mut self, roots: Vec<Symbol>, both: bool) -> Result<Neighborhood> {
        for root in roots {
            if self.result.roots.len() == self.limits.limit {
                self.result.truncated = true;
                break;
            }
            self.result.roots.push(root.id);
            self.queued.insert(root.id);
            self.todo.push_back((root.id, 0));
            self.result.nodes.insert(root.id, root);
        }
        while let Some((id, d)) = self.todo.pop_front() {
            if d >= self.limits.depth {
                continue;
            }
            if self.full() {
                break;
            }
            let node = self.result.nodes[&id].clone();
            self.incoming(&node, d + 1)?;
            // Outbound context is restricted to what the user asked about. Expanding it
            // again from every caller would connect unrelated callers through helpers.
            if both && d == 0 && !self.full() {
                self.outgoing(&node, d + 1)?;
            }
        }
        Ok(self.result)
    }

    fn full(&mut self) -> bool {
        if self.result.edges.len() >= self.limits.limit || Instant::now() >= self.deadline {
            self.result.truncated = true;
            return true;
        }
        false
    }

    fn connect(&mut self, node: Symbol, edge: Edge, follow: bool) {
        // A node shown for outgoing context can later be reached on a path of callers.
        if follow && self.queued.insert(node.id) {
            self.todo.push_back((node.id, edge.distance));
        }
        if self
            .seen
            .insert((edge.from, edge.to, edge.start, edge.kind.clone()))
        {
            self.result.nodes.insert(node.id, node);
            self.result.edges.push(edge);
        }
    }
}

impl Graph {
    pub fn explore(&self, view: &View, query: &str, limits: Limits) -> Result<Exploration> {
        if query.trim().is_empty() || query.len() > 2048 {
            return Err(Error::Query);
        }
        let limits = limits.bounded();
        let mut db = self.connection()?;
        let slot = view.slot();
        let mut index = {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let index = self.prepare(&tx, view, slot, false)?;
            tx.commit()?;
            index
        };
        // Release the writer before traversing. Never join an old manifest to a new graph.
        let tx = db.transaction()?;
        let valid: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM versions WHERE slot=? AND snapshot=?)",
            params![slot, index.snapshot],
            |r| r.get(0),
        )?;
        if !valid {
            return Err(Error::Moved);
        }
        index.semantic = crate::scip::artifacts(&tx, slot)?;
        let (roots, ambiguous) = locate(&tx, slot, query.trim(), limits.limit)?;
        let mut result = Walk::new(&tx, slot, limits).traverse(roots, true)?;
        result.ambiguous = ambiguous;
        tx.commit()?;
        Ok(Exploration { index, result })
    }
}
