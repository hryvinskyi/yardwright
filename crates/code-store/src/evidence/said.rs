//! The digest of everything that was said of a view and holds in it.

use rusqlite::types::ValueRef;
use rusqlite::{Connection, Row};
use yw_code_model::digest::{Digest, Digester};

/// What is said, one kind after the other, each with a name of its own. Every row is told by what it
/// says and never by an id, and the rows come in an order that follows from the same: two views of
/// which the same is said have one digest, whoever spoke first. The order of gaps is part of the answer.
///
/// What was said of facts that the view does not have is left out, since no answer tells of it.
const KINDS: [(&str, &str); 7] = [
    (
        "gap",
        "SELECT gap FROM view_gaps WHERE view = ?1 ORDER BY place",
    ),
    (
        "unread",
        "SELECT unread FROM views WHERE id = ?1 AND unread > 0",
    ),
    (
        "witness",
        "SELECT name, source, revision FROM witnesses WHERE view = ?1 ORDER BY name",
    ),
    (
        "covered",
        "SELECT w.name, b.path FROM witnesses w CROSS JOIN covered c ON c.witness = w.id
            CROSS JOIN bound_files b ON b.id = c.file
            WHERE w.view = ?1 AND b.file IS NOT NULL ORDER BY w.name, b.path",
    ),
    (
        "binding",
        "SELECT r.path, b.reference, w.name, t.path, b.target
            FROM bound_files r CROSS JOIN bindings b ON b.reference_file = r.id
            CROSS JOIN witnesses w ON w.id = b.witness
            CROSS JOIN bound_files t ON t.id = b.target_file
            WHERE r.view = ?1 AND r.file IS NOT NULL AND t.file IS NOT NULL
            ORDER BY r.path, b.reference, w.name, t.path, b.target",
    ),
    (
        "outside",
        "SELECT r.path, b.reference, w.name, o.target
            FROM bound_files r CROSS JOIN bindings_outside b ON b.reference_file = r.id
            CROSS JOIN witnesses w ON w.id = b.witness CROSS JOIN outsides o ON o.id = b.outside
            WHERE r.view = ?1 AND r.file IS NOT NULL
            ORDER BY r.path, b.reference, w.name, o.target",
    ),
    (
        "observation",
        "SELECT p.digest, p.revision, t.path, o.target, o.test, o.result
            FROM reports p CROSS JOIN observations o ON o.report = p.id
            CROSS JOIN bound_files t ON t.id = o.target_file
            WHERE p.view = ?1 AND t.file IS NOT NULL ORDER BY p.digest, t.path, o.target, o.place",
    ),
];

/// The digest of what builds, programs outside and reports said of a view, and of what is not known of
/// it as a whole.
pub(crate) fn said(db: &Connection, view: i64) -> rusqlite::Result<Digest> {
    let mut digester = Digester::new();
    for (kind, statement) in KINDS {
        let mut statement = db.prepare_cached(statement)?;
        let columns = statement.column_count();
        let mut rows = statement.query([view])?;
        while let Some(row) = rows.next()? {
            digester.part(kind.as_bytes());
            for column in 0..columns {
                add(&mut digester, row, column)?;
            }
        }
    }
    Ok(digester.finish())
}

/// Adds the value of a column, with its type, so that no text is taken for a number or for nothing.
fn add(digester: &mut Digester, row: &Row<'_>, column: usize) -> rusqlite::Result<()> {
    match row.get_ref(column)? {
        ValueRef::Null => digester.number(0),
        ValueRef::Integer(number) => digester.number(1).part(&number.to_be_bytes()),
        ValueRef::Real(number) => digester.number(2).part(&number.to_be_bytes()),
        ValueRef::Text(text) => digester.number(3).part(text),
        ValueRef::Blob(bytes) => digester.number(4).part(bytes),
    };
    Ok(())
}
