-- The step a run stands on of the pipeline it follows, as JSON; NULL when it follows the usual order or
-- its machine did not say.
ALTER TABLE runs ADD COLUMN pipeline TEXT;
