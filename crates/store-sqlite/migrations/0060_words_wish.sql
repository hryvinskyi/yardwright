-- What a member asks of the run together with their words, as JSON; NULL when nothing.
ALTER TABLE run_words ADD COLUMN wish TEXT;
-- The names the member gave to sessions of the run, as JSON by the numbers of the sessions; NULL when none.
ALTER TABLE run_marks ADD COLUMN session_names TEXT;
