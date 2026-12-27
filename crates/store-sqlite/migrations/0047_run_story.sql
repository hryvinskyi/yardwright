-- What the change a run published is about, as JSON with whether other members may read it; NULL when
-- its machine told no story.
ALTER TABLE runs ADD COLUMN story TEXT;
