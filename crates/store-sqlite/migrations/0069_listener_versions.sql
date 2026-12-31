-- Whether the machine ends its listening and looks itself over when its member asks; 0 for one that did not
-- say, as an older yw does not.
ALTER TABLE run_listeners ADD COLUMN ends_and_checks INTEGER NOT NULL DEFAULT 0
    CHECK (ends_and_checks IN (0, 1));

-- The version of the yw that listens, as its requests name it; NULL when they named none.
ALTER TABLE run_listeners ADD COLUMN version TEXT;
