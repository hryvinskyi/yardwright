-- The pipelines of a listening checkout whose runs open no pull request, as a JSON list of names; none for one
-- that did not say, as an older yw does not.
ALTER TABLE run_listeners ADD COLUMN answer_only TEXT NOT NULL DEFAULT '[]';
