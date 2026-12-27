-- What the member who runs a run said last to its agent. `key` is the name their client gave the
-- sending, `taken_at` is when the process at the run's work asked for the words, and `heard_at` is
-- when it said that the run has written them down: they are among the run's steps then, and stay here
-- until the next ones, so that the same sending again is known.
CREATE TABLE run_words (
    project_id INTEGER NOT NULL,
    run TEXT NOT NULL,
    key TEXT NOT NULL,
    text TEXT NOT NULL,
    said_at INTEGER NOT NULL,
    taken_at INTEGER,
    heard_at INTEGER,
    PRIMARY KEY (project_id, run),
    FOREIGN KEY (project_id, run) REFERENCES runs (project_id, run)
        ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED
) STRICT, WITHOUT ROWID;
