-- Whether the machine names the files of its trees when its member asks; 0 for one that did not say, as an
-- older yw does not.
ALTER TABLE run_listeners ADD COLUMN names_files INTEGER NOT NULL DEFAULT 0 CHECK (names_files IN (0, 1));
