-- A run can begin from a pull request or from the work another run left, its branch can be named and how
-- it opens its pull request chosen; and a machine can be asked to publish what a run kept, to give its
-- pull request another base, and to go on from commits that others pushed. SQLite changes no check of a
-- table there is, so the orders move to a new one, with every column and every check they had.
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
    kind TEXT NOT NULL CHECK (kind IN ('start', 'stop', 'resume', 'bring_in_base', 'publish', 'retarget',
        'go_on_from')),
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
    -- The branch a start is to work from, NULL for the one its machine's settings name; or the one a pull
    -- request is to go into.
    base TEXT,
    -- The profile whose agents a run is to work with; NULL for those its machine gives every run.
    profile TEXT CHECK (profile IS NULL OR kind = 'start'),
    -- The pipeline a run is to follow; NULL for the one its machine chooses.
    pipeline TEXT CHECK (pipeline IS NULL OR kind = 'start'),
    -- Where a run is to begin, as JSON; NULL for its base.
    starts_from TEXT CHECK (starts_from IS NULL OR (kind = 'start' AND base IS NULL)),
    -- What the branch of a run is to be called; NULL for the name its machine makes.
    branch TEXT CHECK (branch IS NULL OR kind = 'start'),
    -- How a run is to open its pull request; NULL for the way its machine's settings name.
    opens TEXT CHECK (opens IS NULL OR (kind = 'start' AND opens IN ('draft', 'ready'))),
    -- Whether the pull request goes into its new base already.
    moved INTEGER CHECK ((kind = 'retarget') = (moved IS NOT NULL) AND (moved IS NULL OR moved IN (0, 1))),
    -- The commit a run is to go on from.
    head TEXT CHECK ((kind = 'go_on_from') = (head IS NOT NULL)),
    CHECK ((kind = 'start') = (item_id IS NOT NULL)),
    CHECK ((kind = 'start') = (seen IS NOT NULL)),
    CHECK ((kind = 'start') = (run IS NULL)),
    CHECK (base IS NULL OR kind IN ('start', 'retarget')),
    CHECK (kind <> 'retarget' OR base IS NOT NULL),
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
    made_run, refused_at, why, base, profile, pipeline)
SELECT id, project_id, member_id, listener, host, kind, item_id, run, areas, seen, placed_at, taken_at,
    made_run, refused_at, why, base, profile, pipeline
FROM run_orders_before;
DROP TABLE run_orders_before;

-- A listening checkout reads its member's orders every few seconds.
CREATE INDEX run_orders_of_member ON run_orders (project_id, member_id);

-- One order of a kind for one target.
CREATE UNIQUE INDEX run_orders_of_item ON run_orders (project_id, member_id, item_id)
    WHERE kind = 'start';
CREATE UNIQUE INDEX run_orders_of_run ON run_orders (project_id, member_id, kind, run)
    WHERE run IS NOT NULL;

-- Whether a checkout that listens does what the orders above ask.
ALTER TABLE run_listeners ADD COLUMN begins_from INTEGER NOT NULL DEFAULT 0 CHECK (begins_from IN (0, 1));

-- What a run was started with, as JSON, for its member to start another like it; NULL when its machine
-- did not say.
ALTER TABLE runs ADD COLUMN began TEXT;
