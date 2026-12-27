-- The agents a checkout that listens has its runs work with, as JSON; NULL when it does not say.
ALTER TABLE run_listeners ADD COLUMN agents TEXT;
-- The profile whose agents a run is to work with; NULL for those its machine gives every run.
ALTER TABLE run_orders ADD COLUMN profile TEXT CHECK (profile IS NULL OR kind = 'start');
