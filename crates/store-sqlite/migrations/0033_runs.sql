-- A managed run as the machine it runs on last reported it. The state, the round and the checks are
-- the project's; the reason is for the member who runs it alone.
CREATE TABLE runs (
    project_id INTEGER NOT NULL,
    run TEXT NOT NULL,
    member_id INTEGER NOT NULL,
    seq INTEGER NOT NULL CHECK (seq >= 0),
    state TEXT NOT NULL,
    held_up INTEGER NOT NULL CHECK (held_up IN (0, 1)),
    round INTEGER NOT NULL CHECK (round BETWEEN 0 AND 4294967295),
    checks_passed INTEGER,
    checks_total INTEGER,
    reason TEXT,
    started_at INTEGER NOT NULL,
    reported_at INTEGER NOT NULL,
    ended_at INTEGER,
    -- How far its steps were taken, which stays once they are deleted.
    steps_through INTEGER NOT NULL DEFAULT 0 CHECK (steps_through >= 0),
    steps_weight INTEGER NOT NULL DEFAULT 0 CHECK (steps_weight >= 0),
    steps_full INTEGER NOT NULL DEFAULT 0 CHECK (steps_full IN (0, 1)),
    CHECK ((checks_passed IS NULL) = (checks_total IS NULL)),
    PRIMARY KEY (project_id, run),
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX runs_by_end ON runs (project_id, ended_at);
CREATE INDEX runs_by_report ON runs (project_id, reported_at);

-- What a run works on, the item it was started for first. The time is the one of the claim the run
-- took on the item, which tells that claim from every other on it.
CREATE TABLE run_items (
    project_id INTEGER NOT NULL,
    run TEXT NOT NULL,
    position INTEGER NOT NULL CHECK (position >= 0),
    item_id INTEGER NOT NULL,
    claimed_at INTEGER,
    PRIMARY KEY (project_id, run, item_id),
    UNIQUE (project_id, run, position),
    FOREIGN KEY (project_id, run) REFERENCES runs (project_id, run)
        ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX run_items_by_item ON run_items (project_id, item_id);

-- What the agents of a run did, step by step, for the member who runs it alone. `agent` is the
-- helper that did the step, `helper` the one the step says was started or ended.
CREATE TABLE run_steps (
    project_id INTEGER NOT NULL,
    run TEXT NOT NULL,
    seq INTEGER NOT NULL CHECK (seq > 0),
    at INTEGER NOT NULL,
    agent TEXT,
    helper TEXT,
    body TEXT NOT NULL,
    PRIMARY KEY (project_id, run, seq),
    FOREIGN KEY (project_id, run) REFERENCES runs (project_id, run)
        ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED
) STRICT, WITHOUT ROWID;

-- The few steps that start and end the helpers are read with every page of the others.
CREATE INDEX run_steps_of_helpers ON run_steps (project_id, run, seq) WHERE helper IS NOT NULL;
