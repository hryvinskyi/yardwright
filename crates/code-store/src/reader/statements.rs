//! The statements of a reader.
//!
//! `?1` is the view in each of them. Those that look for a name find the ids of the rows first, by an
//! index that holds all it takes, and fetch only those rows that are answered. `CROSS JOIN` keeps the
//! order in which the tables are written, and `INDEXED BY` names the index where there are two: SQLite
//! has no numbers of these tables, and by its guess it reads all files of the view for each row.

/// What every row says of its file, in the order in which the reader takes it. The row has `f` of
/// `files` and `o` of `outlines`.
macro_rules! file {
    () => {
        "f.id, f.path, f.content, f.language, f.conditions, o.module"
    };
}

/// The columns that a declaration is read from.
macro_rules! declaration {
    () => {
        "r.qualified, r.local, r.container, r.name, r.start, r.end, r.signature, r.body, r.declaration"
    };
}

/// The columns that a reference is read from.
macro_rules! reference {
    () => {
        "r.local, r.source, r.name, r.start, r.end, r.reference"
    };
}

macro_rules! file_row {
    ($rest:literal) => {
        concat!(
            "SELECT ",
            file!(),
            ", x.digest, o.lines FROM files f JOIN outlines o ON o.facts = f.facts
                JOIN facts x ON x.id = f.facts WHERE f.view = ?1 AND ",
            $rest
        )
    };
}

/// Rows of `$table` that a page of ids named.
macro_rules! paged {
    ($table:literal, $columns:expr, $page:expr) => {
        concat!(
            "WITH page AS MATERIALIZED (",
            $page,
            ") SELECT ",
            file!(),
            ", ",
            $columns,
            " FROM page p CROSS JOIN ",
            $table,
            " r ON r.id = p.row CROSS JOIN files f ON f.view = ?1 AND f.id = p.file
                CROSS JOIN outlines o ON o.facts = f.facts ORDER BY p.file, r.local"
        )
    };
}

/// Declarations by a condition on their name.
macro_rules! declarations_by_name {
    ($name:literal) => {
        paged!(
            "declarations",
            declaration!(),
            concat!(
                "SELECT f.id AS file, d.id AS row FROM declarations d
                    CROSS JOIN files f INDEXED BY files_by_facts ON f.facts = d.facts AND f.view = ?1
                    WHERE d.shelf = ?2 AND ",
                $name,
                " ORDER BY f.id, d.local LIMIT ?4"
            )
        )
    };
}

/// Rows of `$table`, which is named `r`, that stand in one file, by a condition.
macro_rules! in_file {
    ($table:literal, $columns:expr, $condition:literal) => {
        concat!(
            "SELECT ",
            file!(),
            ", ",
            $columns,
            " FROM files f CROSS JOIN outlines o ON o.facts = f.facts CROSS JOIN ",
            $table,
            " ON r.facts = f.facts WHERE f.view = ?1 AND ",
            $condition
        )
    };
}

/// Bindings whose files are in the view with the facts they were said of.
macro_rules! bindings {
    ($condition:literal) => {
        concat!(
            "SELECT r.file, b.reference, t.file, b.target, w.source, w.revision
                FROM bindings b JOIN bound_files r ON r.id = b.reference_file
                JOIN bound_files t ON t.id = b.target_file JOIN witnesses w ON w.id = b.witness
                WHERE r.file IS NOT NULL AND t.file IS NOT NULL AND ",
            $condition
        )
    };
}

pub(super) const FILE: &str = file_row!("f.path = ?2");
pub(super) const FILES: &str = file_row!("f.path > ?2 ORDER BY f.path LIMIT ?3");
pub(super) const FILES_OF: &str = concat!(
    "SELECT ",
    file!(),
    ", x.digest, o.lines FROM outlines o CROSS JOIN files f INDEXED BY files_by_facts ON f.facts = o.facts AND f.view = ?1
        CROSS JOIN facts x ON x.id = f.facts WHERE o.shelf = ?2 AND o.module = ?3 ORDER BY f.id"
);
pub(super) const PATH_OF: &str = "SELECT path FROM files WHERE view = ?1 AND id = ?2";
pub(super) const TEXT_OF: &str =
    "SELECT f.facts, x.digest, x.text FROM files f JOIN facts x ON x.id = f.facts
    WHERE f.view = ?1 AND f.id = ?2";
pub(super) const TEXT_AT: &str =
    "SELECT f.facts, x.digest, x.text FROM files f JOIN facts x ON x.id = f.facts
    WHERE f.view = ?1 AND f.path = ?2";

pub(super) const NAMED: &str = declarations_by_name!("d.name = ?3");
/// `?5` is the text before which all the names stand.
pub(super) const STARTING: &str = declarations_by_name!("d.name >= ?3 AND d.name < ?5");
pub(super) const DECLARATION: &str = in_file!(
    "declarations r",
    declaration!(),
    "f.id = ?2 AND r.local = ?3"
);
pub(super) const DECLARATION_AT: &str = in_file!(
    "declarations r",
    declaration!(),
    "f.path = ?2 AND r.start <= ?3 AND ?3 < r.end ORDER BY r.local LIMIT 1"
);
pub(super) const MEMBERS: &str = in_file!(
    "declarations r INDEXED BY declarations_by_container",
    declaration!(),
    "f.id = ?2 AND r.container = ?3 ORDER BY r.local"
);
/// `?3` is the code of a lead.
pub(super) const LED_TO: &str = concat!(
    "SELECT ",
    file!(),
    ", ",
    declaration!(),
    " FROM leads l CROSS JOIN files f INDEXED BY files_by_facts ON f.facts = l.facts AND f.view = ?1
        CROSS JOIN outlines o ON o.facts = f.facts
        CROSS JOIN declarations r ON r.facts = l.facts AND r.local = l.place
        WHERE l.shelf = ?2 AND l.role = ?3 AND l.name = ?4 ORDER BY f.id, l.place"
);

pub(super) const IMPORTS: &str = "SELECT i.import FROM files f JOIN imports i ON i.facts = f.facts
    WHERE f.view = ?1 AND f.id = ?2 ORDER BY i.place";
/// `?3` is the code of a lead.
pub(super) const IMPORTS_BY: &str = concat!(
    "SELECT ",
    file!(),
    ", i.import FROM leads l CROSS JOIN files f INDEXED BY files_by_facts ON f.facts = l.facts AND f.view = ?1
        CROSS JOIN outlines o ON o.facts = f.facts
        CROSS JOIN imports i ON i.facts = l.facts AND i.place = l.place
        WHERE l.shelf = ?2 AND l.role = ?3 AND l.name = ?4 ORDER BY f.id, l.place LIMIT ?5"
);
/// `?3` is the code of a lead.
pub(super) const MENTIONS: &str = "SELECT f.path FROM leads l
    CROSS JOIN files f INDEXED BY files_by_facts ON f.facts = l.facts AND f.view = ?1
    WHERE l.shelf = ?2 AND l.role = ?3 AND l.name = ?4 ORDER BY f.id LIMIT ?5";

/// `?5` and `?6` are the id behind which the rows stand.
pub(super) const REFERENCES: &str = paged!(
    "refs",
    reference!(),
    "SELECT f.id AS file, d.id AS row FROM refs d
        CROSS JOIN files f INDEXED BY files_by_facts ON f.facts = d.facts AND f.view = ?1
        WHERE d.shelf = ?2 AND d.name = ?3 AND (f.id, d.local) > (?5, ?6)
        ORDER BY f.id, d.local LIMIT ?4"
);
/// `?4` and `?5` are the id behind which the rows stand.
pub(super) const REFERENCES_FROM: &str = in_file!(
    "refs r INDEXED BY refs_by_source",
    reference!(),
    "f.id = ?2 AND r.source = ?3 AND (f.id, r.local) > (?4, ?5) ORDER BY r.local LIMIT ?6"
);
pub(super) const REFERENCE: &str = in_file!("refs r", reference!(), "f.id = ?2 AND r.local = ?3");
pub(super) const REFERENCE_AT: &str = in_file!(
    "refs r",
    reference!(),
    "f.path = ?2 AND r.start <= ?3 AND ?3 < r.end ORDER BY r.local LIMIT 1"
);

pub(super) const BINDINGS_FROM: &str =
    bindings!("r.view = ?1 AND r.file = ?2 AND b.reference = ?3");
/// `?4` and `?5` are the reference behind which the rows stand.
pub(super) const BINDINGS_TO: &str = bindings!(
    "t.view = ?1 AND t.file = ?2 AND b.target = ?3 AND (r.file, b.reference) > (?4, ?5)
        ORDER BY r.file, b.reference"
);
pub(super) const OBSERVATIONS: &str = "SELECT p.digest, o.test, o.result, p.revision
    FROM bound_files t CROSS JOIN observations o ON o.target_file = t.id
    CROSS JOIN reports p ON p.id = o.report
    WHERE t.view = ?1 AND t.file = ?2 AND o.target = ?3 ORDER BY o.report, o.place LIMIT ?4";

/// The gaps of files whose path stands from `?2` to before `?3`, and that lie between `?4` and `?5` in
/// them; null stands for a whole file.
pub(super) const GAPS_IN_FILES: &str = "SELECT f.path, g.gap FROM files f
    CROSS JOIN gaps g ON g.facts = f.facts
    WHERE f.view = ?1 AND f.path >= ?2 AND f.path < ?3
        AND (?4 IS NULL OR (g.start >= ?4 AND g.end <= ?5))
    ORDER BY f.path, g.place LIMIT ?6";
/// The same of the gaps that the facts of no file state. `?6` says whether those without a path are
/// among them.
pub(super) const GAPS_OF_VIEW: &str = "SELECT gap FROM view_gaps
    WHERE view = ?1 AND ((path IS NULL AND ?6) OR (path >= ?2 AND path < ?3))
        AND (?4 IS NULL OR (start >= ?4 AND end <= ?5))
    ORDER BY place LIMIT ?7";

/// The files of the same range that builds lost, each with the build.
pub(super) const LOST: &str = "SELECT l.path, w.source FROM witnesses w
    CROSS JOIN lost l ON l.witness = w.id CROSS JOIN files f ON f.view = w.view AND f.path = l.path
    WHERE w.view = ?1 AND l.path >= ?2 AND l.path < ?3 ORDER BY l.path, w.name LIMIT ?4";

/// How many files of each language are covered by a build (2), read whole (1) or read in part (0).
pub(super) const COVERAGE: &str = "SELECT f.language, CASE
        WHEN EXISTS (SELECT 1 FROM bound_files b JOIN covered c ON c.file = b.id
            WHERE b.view = f.view AND b.file = f.id) THEN 2
        ELSE o.whole END AS level, count(*)
    FROM files f JOIN outlines o ON o.facts = f.facts WHERE f.view = ?1 GROUP BY 1, 2";

/// The name of a declaration counts for more than the names of what holds it, and its shelf for nothing.
pub(super) const SEARCH: &str = concat!(
    "WITH page AS MATERIALIZED (
        SELECT f.id AS file, d.id AS row, bm25(words, 0.0, 4.0, 1.0, 1.0) AS rank FROM words w
            CROSS JOIN declarations d ON d.id = w.rowid
            CROSS JOIN files f INDEXED BY files_by_facts ON f.facts = d.facts AND f.view = ?1
            WHERE words MATCH ?2 ORDER BY rank, f.id, d.local LIMIT ?3)
    SELECT ",
    file!(),
    ", ",
    declaration!(),
    ", p.rank FROM page p CROSS JOIN declarations r ON r.id = p.row
        CROSS JOIN files f ON f.view = ?1 AND f.id = p.file
        CROSS JOIN outlines o ON o.facts = f.facts ORDER BY p.rank, p.file, r.local"
);
