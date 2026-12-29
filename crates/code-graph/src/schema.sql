PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA cache_size = -12288;
PRAGMA trusted_schema = OFF;

CREATE TABLE IF NOT EXISTS versions (
    slot TEXT PRIMARY KEY, revision TEXT NOT NULL, snapshot TEXT NOT NULL,
    unsupported INTEGER NOT NULL, excluded INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS files (
    id INTEGER PRIMARY KEY, path TEXT NOT NULL, language TEXT NOT NULL, digest BLOB NOT NULL,
    issue TEXT, symbols INTEGER NOT NULL, links INTEGER NOT NULL,
    UNIQUE (path,digest)
);

CREATE TABLE IF NOT EXISTS members (
    slot TEXT NOT NULL, path TEXT NOT NULL, stamp TEXT NOT NULL,
    file INTEGER NOT NULL REFERENCES files, PRIMARY KEY (slot,path)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS by_file ON members(file,slot);

CREATE TABLE IF NOT EXISTS symbols (
    id INTEGER PRIMARY KEY, file INTEGER NOT NULL REFERENCES files ON DELETE CASCADE,
    name TEXT NOT NULL, owner TEXT NOT NULL, kind TEXT NOT NULL, test INTEGER NOT NULL,
    line INTEGER NOT NULL, col INTEGER NOT NULL, start INTEGER NOT NULL, end INTEGER NOT NULL,
    lo INTEGER NOT NULL, hi INTEGER NOT NULL, signature BLOB NOT NULL, body BLOB NOT NULL
);
CREATE INDEX IF NOT EXISTS definitions ON symbols(name,owner,file);
CREATE INDEX IF NOT EXISTS positions ON symbols(file,start);

CREATE TABLE IF NOT EXISTS refs (
    id INTEGER PRIMARY KEY, source INTEGER NOT NULL REFERENCES symbols ON DELETE CASCADE,
    name TEXT NOT NULL, owner TEXT NOT NULL, kind TEXT NOT NULL,
    line INTEGER NOT NULL, col INTEGER NOT NULL, start INTEGER NOT NULL, end INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS incoming ON refs(name,owner,source);
CREATE INDEX IF NOT EXISTS outgoing ON refs(source,start);

CREATE TABLE IF NOT EXISTS artifacts (
    slot TEXT NOT NULL, build TEXT NOT NULL, indexer TEXT NOT NULL, digest TEXT NOT NULL,
    documents INTEGER NOT NULL, occurrences INTEGER NOT NULL,
    PRIMARY KEY(slot,build)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS bindings (
    slot TEXT NOT NULL, build TEXT NOT NULL,
    reference INTEGER NOT NULL REFERENCES refs ON DELETE CASCADE,
    target INTEGER NOT NULL REFERENCES symbols ON DELETE CASCADE,
    PRIMARY KEY (slot,reference,target,build),
    FOREIGN KEY(slot,build) REFERENCES artifacts ON DELETE CASCADE
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS semantic_targets ON bindings(slot,target,reference);
CREATE INDEX IF NOT EXISTS semantic_references ON bindings(reference);
CREATE INDEX IF NOT EXISTS semantic_declarations ON bindings(target);
