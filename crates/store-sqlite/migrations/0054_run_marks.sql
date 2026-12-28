-- With which report a run last began to wait for the member who runs it, or was over; 0 for a run that
-- did so before the server kept this.
ALTER TABLE runs ADD COLUMN turned_seq INTEGER NOT NULL DEFAULT 0 CHECK (turned_seq >= 0);

-- What the member who runs a run keeps of it. A report of its machine replaces the row in `runs` whole,
-- so what a person changed in between is here.
CREATE TABLE run_marks (
    project_id INTEGER NOT NULL,
    run TEXT NOT NULL,
    name TEXT,
    note TEXT,
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    -- The report the run was over with when it was put away.
    archived_seq INTEGER CHECK (archived_seq >= 0),
    -- The last such report the member saw.
    seen_seq INTEGER NOT NULL DEFAULT 0 CHECK (seen_seq >= 0),
    PRIMARY KEY (project_id, run),
    FOREIGN KEY (project_id, run) REFERENCES runs (project_id, run)
        ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED
) STRICT, WITHOUT ROWID;

-- All that a list of runs is made of, so that it is read without the rows themselves, which hold the
-- stories.
CREATE INDEX runs_by_member ON runs
    (project_id, member_id, state, held_up, turned_seq, started_at, reported_at, run);
