//! The files of a view as its rows tell of them.

use std::collections::BTreeMap;

use rusqlite::types::Type;
use rusqlite::{Connection, params};
use yw_code_model::digest::Digest;
use yw_code_model::facts::Condition;
use yw_code_model::names::{Language, RelativePath};

use crate::codec::{Hash, Json, digest, json, text};
use crate::conditions::Parents;

/// A file as the view holds it.
pub(super) struct Member {
    pub(super) id: u64,
    pub(super) stamp: String,
    pub(super) content: Digest,
    pub(super) size: u64,
    pub(super) language: Language,
    pub(super) facts: i64,
    /// Whether the facts are the word of a base.
    pub(super) lent: bool,
    pub(super) conditions: Vec<Condition>,
}

impl Member {
    pub(super) fn write(
        &self,
        db: &Connection,
        view: i64,
        path: &RelativePath,
    ) -> rusqlite::Result<()> {
        db.prepare_cached(
            "INSERT OR REPLACE INTO files VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )?
        .execute(params![
            view,
            self.id,
            path.as_str(),
            self.stamp,
            Hash(self.content),
            self.size,
            self.language.as_str(),
            self.facts,
            self.lent,
            Json(&self.conditions)
        ])?;
        Ok(())
    }
}

/// The files that a view holds.
pub(super) fn members(
    db: &Connection,
    view: i64,
) -> rusqlite::Result<BTreeMap<RelativePath, Member>> {
    db.prepare_cached(
        "SELECT path, id, stamp, content, size, language, facts, lent, conditions
            FROM files WHERE view = ?1",
    )?
    .query_map([view], |row| {
        let member = Member {
            id: row.get(1)?,
            stamp: row.get(2)?,
            content: digest(row, 3)?,
            size: row.get(4)?,
            language: text(row, 5)?,
            facts: row.get(6)?,
            lent: row.get(7)?,
            conditions: json(row, 8)?,
        };
        Ok((text(row, 0)?, member))
    })?
    .collect()
}

/// Works out anew under which conditions each file of the view stands, and gives each file with its
/// facts and its conditions.
pub(super) fn settle_conditions(
    db: &Connection,
    view: i64,
) -> rusqlite::Result<Vec<(u64, i64, Vec<Condition>)>> {
    let mut parents = Parents::default();
    let mut files = Vec::new();
    let mut statement = db.prepare_cached(
        "SELECT f.id, f.facts, f.conditions, o.module, o.children
            FROM files f JOIN outlines o ON o.facts = f.facts WHERE f.view = ?1",
    )?;
    let mut rows = statement.query([view])?;
    while let Some(row) = rows.next()? {
        let module = json(row, 3)?;
        if row.get_ref(4)?.data_type() != Type::Null {
            parents.add(&module, json(row, 4)?);
        }
        let before: Vec<Condition> = json(row, 2)?;
        files.push((row.get(0)?, row.get(1)?, before, module));
    }
    let mut update =
        db.prepare_cached("UPDATE files SET conditions = ?3 WHERE view = ?1 AND id = ?2")?;
    files
        .into_iter()
        .map(|(id, facts, before, module)| {
            let conditions = parents.conditions(&module);
            if conditions != before {
                update.execute(params![view, id, Json(&conditions)])?;
            }
            Ok((id, facts, conditions))
        })
        .collect()
}
