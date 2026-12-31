-- Whether the machine tells of the candidates it checks, and checks and publishes them, when its member asks;
-- 0 for one that did not say, as an older yw does not.
ALTER TABLE run_listeners ADD COLUMN keeps_candidates INTEGER NOT NULL DEFAULT 0
    CHECK (keeps_candidates IN (0, 1));
