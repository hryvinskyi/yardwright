-- The machine a run works on, for the member who runs it alone. A yw that does not name it leaves
-- both empty.
ALTER TABLE runs ADD COLUMN machine TEXT;
ALTER TABLE runs ADD COLUMN host TEXT CHECK ((host IS NULL) = (machine IS NULL));

-- The checkouts that listen for what their member asks from the browser, as each was last heard.
CREATE TABLE run_listeners (
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    checkout TEXT NOT NULL,
    machine TEXT NOT NULL,
    host TEXT NOT NULL,
    repository TEXT NOT NULL,
    room INTEGER NOT NULL CHECK (room BETWEEN 0 AND 4294967295),
    -- The keys of the runs that rest there, as a JSON list.
    resting TEXT NOT NULL,
    seen_at INTEGER NOT NULL,
    PRIMARY KEY (project_id, member_id, checkout),
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT, WITHOUT ROWID;

-- What a member asked of one of those checkouts and what became of it. One that was carried out is
-- deleted. `made_run` is the key of the run a start begins, which nothing has reported yet when the
-- order is taken, so it refers to no row.
CREATE TABLE run_orders (
    id INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    listener TEXT NOT NULL,
    host TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('start', 'stop', 'resume')),
    item_id INTEGER,
    run TEXT,
    -- The areas a start is to claim, as a JSON list.
    areas TEXT NOT NULL,
    seen TEXT,
    placed_at INTEGER NOT NULL,
    taken_at INTEGER,
    made_run TEXT,
    refused_at INTEGER,
    why TEXT,
    CHECK ((kind = 'start') = (item_id IS NOT NULL)),
    CHECK ((kind = 'start') = (seen IS NOT NULL)),
    CHECK ((kind = 'start') = (run IS NULL)),
    CHECK (made_run IS NULL OR taken_at IS NOT NULL),
    CHECK ((refused_at IS NULL) = (why IS NULL)),
    CHECK (taken_at IS NULL OR refused_at IS NULL),
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, run) REFERENCES runs (project_id, run)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

-- A listening checkout reads its member's orders every few seconds.
CREATE INDEX run_orders_of_member ON run_orders (project_id, member_id);

-- One order of a kind for one target.
CREATE UNIQUE INDEX run_orders_of_item ON run_orders (project_id, member_id, item_id)
    WHERE kind = 'start';
CREATE UNIQUE INDEX run_orders_of_run ON run_orders (project_id, member_id, kind, run)
    WHERE run IS NOT NULL;
