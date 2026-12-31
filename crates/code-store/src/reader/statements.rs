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
        "f.id, f.path, f.content, f.language, f.conditions, o.module, f.facts, o.refs, o.block"
    };
}

/// The columns that a declaration is read from.
macro_rules! declaration {
    () => {
        "r.qualified, r.local, r.container, r.name, r.start, r.end, r.signature, r.body, r.declaration"
    };
}

/// A file and where its references are.
macro_rules! known_file {
    ($condition:literal) => {
        concat!(
            "SELECT ",
            file!(),
            " FROM files f JOIN outlines o ON o.facts = f.facts WHERE f.view = ?1 AND ",
            $condition
        )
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

/// Declarations by a condition on their name.
macro_rules! declarations_by_name {
    ($name:literal) => {
        concat!(
            "WITH page AS MATERIALIZED (
                SELECT f.id AS file, d.id AS row FROM declarations d
                    CROSS JOIN files f INDEXED BY files_by_facts ON f.facts = d.facts AND f.view = ?1
                    WHERE d.shelf = ?2 AND ",
            $name,
            " ORDER BY f.id, d.local LIMIT ?4) SELECT ",
            file!(),
            ", ",
            declaration!(),
            " FROM page p CROSS JOIN declarations r ON r.id = p.row
                CROSS JOIN files f ON f.view = ?1 AND f.id = p.file
                CROSS JOIN outlines o ON o.facts = f.facts ORDER BY p.file, r.local"
        )
    };
}

/// Declarations of one file by a condition. `$rows` are `declarations`, which are named `r`.
macro_rules! in_file {
    ($rows:literal, $condition:literal) => {
        concat!(
            "SELECT ",
            file!(),
            ", ",
            declaration!(),
            " FROM files f CROSS JOIN outlines o ON o.facts = f.facts CROSS JOIN ",
            $rows,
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

pub(super) const KNOWN: &str = known_file!("f.id = ?2");
pub(super) const KNOWN_AT: &str = known_file!("f.path = ?2");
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

pub(super) const SKELETON: &str =
    "SELECT s.skeleton FROM files f JOIN skeletons s ON s.facts = f.facts
    WHERE f.view = ?1 AND f.id = ?2";

pub(super) const NAMED: &str = declarations_by_name!("d.name = ?3");
/// `?5` is the text before which all the names stand.
pub(super) const STARTING: &str = declarations_by_name!("d.name >= ?3 AND d.name < ?5");
pub(super) const DECLARATION: &str = in_file!("declarations r", "f.id = ?2 AND r.local = ?3");
pub(super) const DECLARATION_AT: &str = in_file!(
    "declarations r",
    "f.path = ?2 AND r.start <= ?3 AND ?3 < r.end ORDER BY r.local LIMIT 1"
);
pub(super) const MEMBERS: &str = in_file!(
    "declarations r INDEXED BY declarations_by_container",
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

/// The references of a name in each file from `?4` on.
pub(super) const USES: &str = "SELECT f.id, u.locals FROM uses u
    CROSS JOIN files f INDEXED BY files_by_facts ON f.facts = u.facts AND f.view = ?1
    WHERE u.shelf = ?2 AND u.name = ?3 AND f.id >= ?4 ORDER BY f.id";
/// The references that the declaration `?2` of the facts `?1` makes, those behind `?3`.
pub(super) const RUNS: &str = "SELECT first, last FROM runs
    WHERE facts = ?1 AND source = ?2 AND last > ?3 ORDER BY first";
pub(super) const BLOCK: &str = "SELECT rows FROM refs WHERE id = ?1 AND facts = ?2";
/// The blocks of the facts `?1` in which something may stand at the offset `?2`.
pub(super) const BLOCKS_AT: &str = "SELECT id FROM refs
    WHERE facts = ?1 AND start <= ?2 AND ?2 < end ORDER BY id";

pub(super) const BINDINGS_FROM: &str =
    bindings!("r.view = ?1 AND r.file = ?2 AND b.reference = ?3");
pub(super) const BINDINGS_OUTSIDE: &str =
    "SELECT r.file, b.reference, o.target, w.source, w.revision
    FROM bindings_outside b JOIN bound_files r ON r.id = b.reference_file
    JOIN outsides o ON o.id = b.outside JOIN witnesses w ON w.id = b.witness
    WHERE r.view = ?1 AND r.file = ?2 AND b.reference = ?3";
/// `?4` and `?5` are the reference behind which the rows stand.
pub(super) const BINDINGS_TO: &str = bindings!(
    "t.view = ?1 AND t.file = ?2 AND b.target = ?3 AND (r.file, b.reference) > (?4, ?5)
        ORDER BY r.file, b.reference"
);
pub(super) const OBSERVATIONS: &str = "SELECT p.digest, o.test, o.result, p.revision
    FROM bound_files t CROSS JOIN observations o ON o.target_file = t.id
    CROSS JOIN reports p ON p.id = o.report
    WHERE t.view = ?1 AND t.file = ?2 AND o.target = ?3 ORDER BY p.digest, o.place LIMIT ?4";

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

/// The declarations that a word finds, each with how many words the index holds of it.
pub(super) const FOUND: &str = "SELECT f.id, d.local, d.id, z.sz FROM words w
    CROSS JOIN declarations d ON d.id = w.rowid
    CROSS JOIN files f INDEXED BY files_by_facts ON f.facts = d.facts AND f.view = ?1
    CROSS JOIN words_docsize z ON z.id = d.id WHERE words MATCH ?2";

/// Every place in a declaration at which a word stands that is among those from `?1` to `?2`, and whether
/// it is its own name.
pub(super) const WORD_PLACES: &str = "SELECT doc, col = 'name' FROM word_places
    WHERE term >= ?1 AND term <= ?2 AND col <> 'shelf'";

/// How many words the index holds of each declaration of the view.
pub(super) const LENGTHS: &str =
    "SELECT z.sz FROM files f CROSS JOIN declarations d ON d.facts = f.facts
    CROSS JOIN words_docsize z ON z.id = d.id WHERE f.view = ?1";

pub(super) const IS_BUILT: &str = "SELECT EXISTS (SELECT 1 FROM witnesses
        WHERE view = ?1 AND name NOT GLOB 'adapter:*')
    OR EXISTS (SELECT 1 FROM reports WHERE view = ?1)";

pub(super) const IS_SPOKEN_OF: &str = "SELECT EXISTS (SELECT 1 FROM witnesses WHERE view = ?1)
    OR EXISTS (SELECT 1 FROM reports WHERE view = ?1)";

/// Of every reference in a file that both views have and that builds cover in both: the pairs of each
/// view once, and whether the target is in such a file or outside. A pair of both views stands there
/// twice.
pub(super) const BOUND_OTHERWISE: &str = "WITH same AS MATERIALIZED (
        SELECT a.path AS path, a.id AS old, n.id AS new FROM files a
            JOIN files n ON n.view = ?2 AND n.path = a.path
            WHERE a.view = ?1 AND n.content = a.content AND n.facts = a.facts),
    ends AS MATERIALIZED (
        SELECT b.id AS id, s.path AS path, 0 AS side FROM same s
            JOIN bound_files b ON b.view = ?1 AND b.file = s.old
        UNION ALL SELECT b.id, s.path, 1 FROM same s
            JOIN bound_files b ON b.view = ?2 AND b.file = s.new),
    both AS MATERIALIZED (
        SELECT e.path AS path FROM ends e
            WHERE EXISTS (SELECT 1 FROM covered c WHERE c.file = e.id)
            GROUP BY e.path HAVING count(DISTINCT e.side) = 2),
    programs AS MATERIALIZED (
        SELECT id FROM witnesses WHERE view IN (?1, ?2) AND name GLOB 'adapter:*'),
    pairs AS (
        SELECT DISTINCT r.side, r.path AS path, b.reference AS reference, t.path AS target_path,
                b.target AS target, NULL AS outside, t.path IS NOT NULL AS known
            FROM both CROSS JOIN ends r ON r.path = both.path
            CROSS JOIN bindings b ON b.reference_file = r.id
            LEFT JOIN ends t ON t.id = b.target_file
            WHERE b.witness NOT IN programs
        UNION ALL SELECT DISTINCT r.side, r.path, b.reference, NULL, NULL, o.target, 1
            FROM both CROSS JOIN ends r ON r.path = both.path
            CROSS JOIN bindings_outside b ON b.reference_file = r.id
            JOIN outsides o ON o.id = b.outside
            WHERE b.witness NOT IN programs),
    told AS (
        SELECT path, reference, count(*) AS times, min(known) AS known FROM pairs
            GROUP BY path, reference, target_path, target, outside)
    SELECT DISTINCT path FROM (SELECT path FROM told
        GROUP BY path, reference HAVING min(times) = 1 AND min(known) = 1) ORDER BY path";
