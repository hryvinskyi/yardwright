-- A machine can be asked to bring its base into the branch of a run, and a start can name the base its
-- run works from. SQLite changes no check of a table there is, so the orders move to a new one.
ALTER TABLE run_orders RENAME TO run_orders_before;
DROP INDEX run_orders_of_member;
DROP INDEX run_orders_of_item;
DROP INDEX run_orders_of_run;

CREATE TABLE run_orders (
    id INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    listener TEXT NOT NULL,
    host TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('start', 'stop', 'resume', 'bring_in_base')),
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
    -- The branch a start is to work from; none for the one its machine's settings name.
    base TEXT,
    CHECK ((kind = 'start') = (item_id IS NOT NULL)),
    CHECK ((kind = 'start') = (seen IS NOT NULL)),
    CHECK ((kind = 'start') = (run IS NULL)),
    CHECK (base IS NULL OR kind = 'start'),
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

INSERT INTO run_orders (id, project_id, member_id, listener, host, kind, item_id, run, areas, seen, placed_at, taken_at,
    made_run, refused_at, why)
SELECT id, project_id, member_id, listener, host, kind, item_id, run, areas, seen, placed_at, taken_at,
    made_run, refused_at, why
FROM run_orders_before;
DROP TABLE run_orders_before;

-- A listening checkout reads its member's orders every few seconds.
CREATE INDEX run_orders_of_member ON run_orders (project_id, member_id);

-- One order of a kind for one target.
CREATE UNIQUE INDEX run_orders_of_item ON run_orders (project_id, member_id, item_id)
    WHERE kind = 'start';
CREATE UNIQUE INDEX run_orders_of_run ON run_orders (project_id, member_id, kind, run)
    WHERE run IS NOT NULL;
