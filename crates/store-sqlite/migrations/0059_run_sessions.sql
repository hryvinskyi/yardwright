-- The sessions of the run, for the member who runs it alone, as JSON; NULL when its machine did not say.
ALTER TABLE runs ADD COLUMN sessions TEXT;
-- The number of the session the step belongs to; NULL when its machine did not say, as an older yw does not.
ALTER TABLE run_steps ADD COLUMN session INTEGER CHECK (session > 0);
