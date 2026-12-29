//! Import a trusted build's symbol bindings. Read one length-delimited SCIP document at a time.
//! Unmatched occurrences stay out of the graph. Indexers never supply source text for display.
use crate::{Error, Graph, Result, View, hex};
use prost::Message;
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    revision: String,
    project_root: String,
    build: String,
    indexer: String,
    version: String,
    sha256: String,
    files: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Artifact {
    pub build: String,
    pub indexer: String,
    pub digest: String,
    pub documents: usize,
    pub occurrences: usize,
    pub bindings: usize,
}

pub(super) fn artifacts(db: &Connection, slot: &str) -> Result<Vec<Artifact>> {
    Ok(db
        .prepare(
            "SELECT a.build,a.indexer,a.digest,a.documents,a.occurrences,
        (SELECT count(*) FROM bindings b WHERE b.slot=a.slot AND b.build=a.build)
        FROM artifacts a WHERE slot=? ORDER BY build",
        )?
        .query_map([slot], |r| {
            Ok(Artifact {
                build: r.get(0)?,
                indexer: r.get(1)?,
                digest: r.get(2)?,
                documents: r.get(3)?,
                occurrences: r.get(4)?,
                bindings: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

// Wire fields from scip.proto. Unknown per-document fields, including documentation, are skipped.
#[derive(Message)]
struct Metadata {
    #[prost(message, optional, tag = "2")]
    tool: Option<Tool>,
    #[prost(string, tag = "3")]
    root: String,
}
#[derive(Message)]
struct Tool {
    #[prost(string, tag = "1")]
    name: String,
    #[prost(string, tag = "2")]
    version: String,
}
#[derive(Message)]
struct Document {
    #[prost(string, tag = "1")]
    path: String,
    #[prost(message, repeated, tag = "2")]
    occurrences: Vec<Occurrence>,
    #[prost(int32, tag = "6")]
    encoding: i32,
}
#[derive(Message)]
struct Occurrence {
    #[prost(int32, repeated, tag = "1")]
    range: Vec<i32>,
    #[prost(string, tag = "2")]
    symbol: String,
    #[prost(int32, tag = "3")]
    roles: i32,
    #[prost(message, optional, tag = "8")]
    single: Option<Single>,
    #[prost(message, optional, tag = "9")]
    multi: Option<Multi>,
}
#[derive(Message)]
struct Single {
    #[prost(int32, tag = "1")]
    line: i32,
    #[prost(int32, tag = "2")]
    start: i32,
    #[prost(int32, tag = "3")]
    end: i32,
}
#[derive(Message)]
struct Multi {
    #[prost(int32, tag = "1")]
    line: i32,
    #[prost(int32, tag = "2")]
    start: i32,
    #[prost(int32, tag = "3")]
    end_line: i32,
    #[prost(int32, tag = "4")]
    end: i32,
}

impl Occurrence {
    fn offsets(&self) -> Option<(i32, i32, i32, i32)> {
        if let Some(s) = &self.single {
            return Some((s.line, s.start, s.line, s.end));
        }
        if let Some(m) = &self.multi {
            return Some((m.line, m.start, m.end_line, m.end));
        }
        match self.range.as_slice() {
            [line, start, end] => Some((*line, *start, *line, *end)),
            [line, start, last, end] => Some((*line, *start, *last, *end)),
            _ => None,
        }
    }
}

fn byte_at(lines: &[(usize, &str)], line: i32, column: i32, encoding: i32) -> Result<usize> {
    let &(offset, text) = usize::try_from(line)
        .ok()
        .and_then(|line| lines.get(line))
        .ok_or(Error::Artifact)?;
    let target = usize::try_from(column).map_err(|_| Error::Artifact)?;
    if encoding == 1 && text.is_char_boundary(target) {
        return Ok(offset + target);
    }
    let mut units = 0;
    for (byte, c) in text.char_indices() {
        if units == target {
            return Ok(offset + byte);
        }
        units += match encoding {
            2 => c.len_utf16(),
            3 => 1,
            _ => return Err(Error::Artifact),
        };
    }
    if units == target {
        Ok(offset + text.len())
    } else {
        Err(Error::Artifact)
    }
}

fn document(db: &Connection, doc: Document, data: &[u8]) -> Result<usize> {
    let src = std::str::from_utf8(data).map_err(|_| Error::Artifact)?;
    if !(1..=3).contains(&doc.encoding) {
        return Err(Error::Artifact);
    }
    let mut position = 0;
    let lines = src
        .split('\n')
        .map(|s| {
            let start = position;
            position += s.len() + 1;
            (start, s.trim_end_matches('\r'))
        })
        .collect::<Vec<_>>();
    let file: i64 = db.query_row(
        "SELECT file FROM members WHERE slot='revision' AND path=?",
        [&doc.path],
        |r| r.get(0),
    )?;
    let count = doc.occurrences.len();
    let mut insert = db.prepare_cached("INSERT INTO occurrences VALUES(?,?,?,?,?)")?;
    for occ in doc.occurrences {
        if occ.symbol.is_empty() {
            continue;
        }
        let (l, c, r, e) = occ.offsets().ok_or(Error::Artifact)?;
        let start = byte_at(&lines, l, c, doc.encoding)?;
        let end = byte_at(&lines, r, e, doc.encoding)?;
        if end < start {
            return Err(Error::Artifact);
        }
        let symbol = if occ.symbol.starts_with("local ") {
            format!("{file}:{}", occ.symbol)
        } else {
            occ.symbol
        };
        insert.execute(params![file, start, end, symbol, occ.roles & 1 != 0])?;
    }
    Ok(count)
}

fn varint(reader: &mut impl Read, hash: &mut Sha256) -> Result<Option<u64>> {
    let mut value = 0;
    let mut buf = [0u8];
    for shift in (0..63).step_by(7) {
        if reader.read(&mut buf)? == 0 {
            if shift == 0 {
                return Ok(None);
            }
            return Err(Error::Artifact);
        }
        hash.update(buf);
        value |= u64::from(buf[0] & 127) << shift;
        if buf[0] < 128 {
            return Ok(Some(value));
        }
    }
    Err(Error::Artifact)
}

impl Graph {
    /// The caller selects the artifact and its build manifest. No build tools run.
    pub fn import_scip(&self, file: &Path, manifest: &Path) -> Result<Artifact> {
        let input = File::open(manifest)?;
        if input.metadata()?.len() > 32 * 1024 * 1024 {
            return Err(Error::Artifact);
        }
        let manifest: Manifest =
            serde_json::from_reader(BufReader::new(input)).map_err(|_| Error::Artifact)?;
        for value in [
            &manifest.build,
            &manifest.indexer,
            &manifest.version,
            &manifest.project_root,
        ] {
            if value.is_empty() || value.len() > 512 || value.chars().any(char::is_control) {
                return Err(Error::Artifact);
            }
        }
        let view = View::Revision(manifest.revision.clone());
        let census = self.census(&view)?;
        if census.revision != manifest.revision || manifest.files.is_empty() {
            return Err(Error::Artifact);
        }
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        self.prepare(&tx, &view, "revision", false)?;
        tx.execute_batch("CREATE TEMP TABLE occurrences(file INTEGER,start INTEGER,end INTEGER,symbol TEXT,def INTEGER);
            CREATE INDEX occ_targets ON occurrences(symbol,def);")?;
        let mut read = BufReader::new(File::open(file)?);
        let mut seen = BTreeSet::new();
        let mut verified = false;
        let mut count = 0;
        let mut batch = None;
        let mut hash = Sha256::new();
        while let Some(key) = varint(&mut read, &mut hash)? {
            let size = varint(&mut read, &mut hash)?.ok_or(Error::Artifact)?;
            if key & 7 != 2 || size > 16 * 1024 * 1024 {
                return Err(Error::Artifact);
            }
            let mut chunk = vec![0; usize::try_from(size).map_err(|_| Error::Artifact)?];
            read.read_exact(&mut chunk)?;
            hash.update(&chunk);
            match key >> 3 {
                1 => {
                    let meta = Metadata::decode(chunk.as_slice()).map_err(|_| Error::Artifact)?;
                    let tool = meta.tool.ok_or(Error::Artifact)?;
                    if verified
                        || tool.name != manifest.indexer
                        || tool.version != manifest.version
                        || meta.root != manifest.project_root
                    {
                        return Err(Error::Artifact);
                    }
                    verified = true;
                }
                2 => {
                    let doc = Document::decode(chunk.as_slice()).map_err(|_| Error::Artifact)?;
                    if !seen.insert(doc.path.clone()) {
                        return Err(Error::Artifact);
                    }
                    let entry = census.files.get(&doc.path).ok_or(Error::Artifact)?;
                    let bytes = self
                        .repo
                        .read(&entry.src, &doc.path, &mut batch)?
                        .ok_or(Error::Artifact)?;
                    if manifest.files.get(&doc.path) != Some(&hex(&Sha256::digest(&bytes))) {
                        return Err(Error::Artifact);
                    }
                    count += document(&tx, doc, &bytes)?;
                }
                _ => {}
            }
        }
        if !verified
            || seen.len() != manifest.files.len()
            || hex(&hash.finalize()) != manifest.sha256
        {
            return Err(Error::Artifact);
        }
        let indexer = format!("{} {}", manifest.indexer, manifest.version);
        tx.execute(
            "DELETE FROM artifacts WHERE slot='revision' AND build=?",
            [&manifest.build],
        )?;
        tx.execute(
            "INSERT INTO artifacts VALUES('revision',?,?,?,?,?)",
            params![manifest.build, indexer, manifest.sha256, seen.len(), count],
        )?;
        let bindings=tx.execute("INSERT OR IGNORE INTO bindings(slot,build,reference,target)
            SELECT 'revision',?1,r.id,d.id FROM occurrences a
            JOIN occurrences b ON b.symbol=a.symbol AND b.def=1
            JOIN symbols d ON d.file=b.file AND d.start=b.start AND d.end=b.end AND d.kind!='file'
            JOIN symbols s ON s.file=a.file JOIN refs r ON r.source=s.id AND r.start=a.start AND r.end=a.end
            WHERE a.def=0 AND r.kind!='implements'",[&manifest.build])?;
        tx.commit()?;
        Ok(Artifact {
            build: manifest.build,
            indexer,
            digest: manifest.sha256,
            documents: seen.len(),
            occurrences: count,
            bindings,
        })
    }
}
