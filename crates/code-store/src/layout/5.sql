-- What a model made of a text that describes a definition: its numbers, each as a little-endian
-- f32.
CREATE TABLE IF NOT EXISTS vectors (
    id INTEGER PRIMARY KEY, shelf INTEGER NOT NULL REFERENCES shelves ON DELETE CASCADE,
    model TEXT NOT NULL, digest BLOB NOT NULL, numbers BLOB NOT NULL, UNIQUE (shelf, model, digest)
);

-- The vector that a definition of a view has.
CREATE TABLE IF NOT EXISTS described (
    view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE, file INTEGER NOT NULL,
    local INTEGER NOT NULL, vector INTEGER NOT NULL REFERENCES vectors, PRIMARY KEY (view, file, local)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS described_by_vector ON described (vector);

-- The model whose vectors a view has all of, and how many of its definitions are to have none.
CREATE TABLE IF NOT EXISTS described_views (
    view INTEGER PRIMARY KEY REFERENCES views ON DELETE CASCADE, model TEXT NOT NULL,
    left_out INTEGER NOT NULL
);

-- Every place at which a word stands in `words`. It holds nothing of its own.
CREATE VIRTUAL TABLE IF NOT EXISTS word_places USING fts5vocab (words, instance);

-- When somebody last asked about a view, or began to make it, in milliseconds since the beginning of
-- 1970. No two views have the same number but 0, which stands for those of which it is not known.
ALTER TABLE views ADD COLUMN asked INTEGER NOT NULL DEFAULT 0;
