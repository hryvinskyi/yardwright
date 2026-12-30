-- How the open pull request of a run differs from what the run knows of it, as JSON, for its member to
-- settle; NULL when nothing differs, and when its machine did not say.
ALTER TABLE runs ADD COLUMN drift TEXT;
