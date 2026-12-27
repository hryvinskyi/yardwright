-- The pictures the stories of runs name, one of a digest for each run: what it holds, or why that is
-- not kept. no_room: the project's files left no room for it. old: it went at its date.
CREATE TABLE run_pictures (
    project_id INTEGER NOT NULL,
    run TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    size INTEGER NOT NULL,
    width INTEGER NOT NULL,
    height INTEGER NOT NULL,
    at INTEGER NOT NULL,
    missing TEXT CHECK (missing IN ('no_room', 'old')),
    -- The last column, so that reading the others does not read it.
    content BLOB,
    PRIMARY KEY (project_id, run, sha256),
    FOREIGN KEY (project_id, run) REFERENCES runs (project_id, run) ON DELETE CASCADE
        DEFERRABLE INITIALLY DEFERRED,
    CHECK ((content IS NULL) = (missing IS NOT NULL))
) STRICT;
