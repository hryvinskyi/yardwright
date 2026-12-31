-- The number of the turn of the run's agent that ended with the step; NULL for every other step.
ALTER TABLE run_steps ADD COLUMN turn INTEGER CHECK (turn > 0);
