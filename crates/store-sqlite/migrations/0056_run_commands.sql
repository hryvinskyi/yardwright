-- Whether the machine takes commands from its member's browser; 0 for one that did not say, as an older
-- yw does not.
ALTER TABLE run_listeners ADD COLUMN takes_commands INTEGER NOT NULL DEFAULT 0 CHECK (takes_commands IN (0, 1));
