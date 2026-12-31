//! The tables, and how those of an older layout become the present ones.

use std::thread;
use std::time::{Duration, Instant};

use rusqlite::{Connection, TransactionBehavior};

use crate::error::StoreError;
use crate::facts;

/// How long it is between two tries of what SQLite does not wait for.
const PAUSE: Duration = Duration::from_millis(5);

/// What leads from one layout to the next.
struct Step {
    /// The layout it leads to.
    layout: u32,
    /// The statements that change the tables.
    tables: &'static str,
    /// Fills the new tables from what is there, and deletes what may not be kept as it is. No step asks for
    /// a file.
    fill: fn(&Connection) -> Result<(), StoreError>,
}

/// Every step there has been, the oldest first. A new store goes through all of them.
const STEPS: [Step; 5] = [
    Step {
        layout: 1,
        tables: include_str!("layout/1.sql"),
        fill: |_| Ok(()),
    },
    Step {
        layout: 2,
        tables: include_str!("layout/2.sql"),
        fill: facts::make_all_rows,
    },
    Step {
        layout: 3,
        tables: include_str!("layout/3.sql"),
        fill: |_| Ok(()),
    },
    Step {
        layout: 4,
        tables: include_str!("layout/4.sql"),
        fill: facts::make_all_skeletons,
    },
    Step {
        layout: 5,
        tables: include_str!("layout/5.sql"),
        fill: facts::forget_plain_texts,
    },
];

/// The layout that this version of the program keeps its tables in.
pub fn latest_layout() -> u32 {
    STEPS.iter().map(|step| step.layout).max().unwrap_or(0)
}

/// The layout from which on the steps go on. Tables may have the number of the fifth one and lack the
/// column that it adds last; its step passes over the tables that are there.
fn reached(db: &Connection) -> Result<u32, StoreError> {
    const FIFTH: u32 = 5;
    let found = version(db)?;
    let is_whole = found != FIFTH
        || db
            .prepare("SELECT 1 FROM pragma_table_info('views') WHERE name = 'asked'")?
            .exists([])?;
    Ok(if is_whole { found } else { FIFTH - 1 })
}

/// The layout of the tables that a connection sees.
pub(crate) fn version(db: &Connection) -> Result<u32, StoreError> {
    Ok(db.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

/// Brings the tables to the present layout, all steps or none, and waits so long for others that do the
/// same. Tables of a later layout are refused before anything is written.
pub(crate) fn bring_up_to_date(db: &mut Connection, patience: Duration) -> Result<(), StoreError> {
    let known = latest_layout();
    let found = version(db)?;
    if found > known {
        return Err(StoreError::NewerLayout { found, known });
    }
    if reached(db)? == known {
        return Ok(());
    }
    write_ahead(db, patience)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Somebody else may have done it while this one waited.
    let found = reached(&tx)?;
    for step in STEPS.iter().filter(|step| step.layout > found) {
        tx.execute_batch(step.tables)?;
        (step.fill)(&tx)?;
        tx.pragma_update(None, "user_version", step.layout)?;
    }
    tx.commit()?;
    Ok(())
}

/// Lets readers read while somebody writes. The file remembers it; a store in memory has no log and
/// stays as it is.
fn write_ahead(db: &Connection, patience: Duration) -> Result<(), StoreError> {
    let begin = Instant::now();
    loop {
        // SQLite does not wait here by itself when somebody else opens the file.
        let Err(error) = db.pragma_update_and_check(None, "journal_mode", "wal", |_| Ok(())) else {
            return Ok(());
        };
        let error = StoreError::from(error);
        if !matches!(error, StoreError::Busy) || begin.elapsed() >= patience {
            return Err(error);
        }
        thread::sleep(PAUSE);
    }
}
