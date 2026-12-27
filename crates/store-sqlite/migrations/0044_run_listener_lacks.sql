-- What the machine of a listening checkout lacks to open the pull request of a run, as a JSON list.
ALTER TABLE run_listeners ADD COLUMN lacks TEXT NOT NULL DEFAULT '[]';
