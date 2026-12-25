-- What a managed run changed against the commit its work goes from, as its machine last told it: one
-- row for a run. `told` is how many times it was told, so that a page knows when to read it again. The
-- counts are those of `body`, which is the whole of it as JSON, so that the board counts what a run
-- changed without reading its lines.
CREATE TABLE run_changes (
    project_id INTEGER NOT NULL,
    run TEXT NOT NULL,
    told INTEGER NOT NULL,
    files INTEGER NOT NULL,
    added INTEGER NOT NULL,
    removed INTEGER NOT NULL,
    body TEXT NOT NULL,
    PRIMARY KEY (project_id, run),
    FOREIGN KEY (project_id, run) REFERENCES runs (project_id, run)
        ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED
) STRICT;
