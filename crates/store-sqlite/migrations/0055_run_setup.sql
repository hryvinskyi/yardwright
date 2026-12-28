-- Whether the machine shows and changes how its runs work when its member asks; 0 for one that did not
-- say, as an older yw does not.
ALTER TABLE run_listeners ADD COLUMN shows_setup INTEGER NOT NULL DEFAULT 0 CHECK (shows_setup IN (0, 1));
