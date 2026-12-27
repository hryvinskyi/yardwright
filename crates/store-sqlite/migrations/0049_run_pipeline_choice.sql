-- The pipelines a run of a checkout that listens can follow, as JSON; NULL when it does not say.
ALTER TABLE run_listeners ADD COLUMN pipelines TEXT;
-- The pipeline a run is to follow; NULL for the one its machine chooses.
ALTER TABLE run_orders ADD COLUMN pipeline TEXT CHECK (pipeline IS NULL OR kind = 'start');
