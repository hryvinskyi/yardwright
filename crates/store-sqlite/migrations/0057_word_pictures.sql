-- The pictures a member adds to what they say to the agent of a run. `key` is the name their client
-- gave the sending of the picture, `words` is the key of the words it goes with, NULL until some name
-- it, and `place` is its place among their pictures. A picture outlives the row of its words, which
-- holds only what was said last: the agent has it, and it goes with the steps of the run.
CREATE TABLE run_word_pictures (
    project_id INTEGER NOT NULL,
    run TEXT NOT NULL,
    key TEXT NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL,
    size INTEGER NOT NULL CHECK (size > 0),
    at INTEGER NOT NULL,
    words TEXT,
    place INTEGER,
    -- The last column, so that reading the others does not read it.
    content BLOB NOT NULL,
    PRIMARY KEY (project_id, run, key),
    CHECK ((words IS NULL) = (place IS NULL)),
    FOREIGN KEY (project_id, run) REFERENCES runs (project_id, run) ON DELETE CASCADE
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

-- When a yw that takes no pictures came for the words, to look at them or to take them.
ALTER TABLE run_words ADD COLUMN too_old_at INTEGER;
