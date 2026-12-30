-- What a model made of a text that describes a definition: its numbers, each as a little-endian
-- f32.
CREATE TABLE vectors (
    id INTEGER PRIMARY KEY, shelf INTEGER NOT NULL REFERENCES shelves ON DELETE CASCADE,
    model TEXT NOT NULL, digest BLOB NOT NULL, numbers BLOB NOT NULL, UNIQUE (shelf, model, digest)
);

-- The vector that a definition of a view has.
CREATE TABLE described (
    view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE, file INTEGER NOT NULL,
    local INTEGER NOT NULL, vector INTEGER NOT NULL REFERENCES vectors, PRIMARY KEY (view, file, local)
) WITHOUT ROWID;
CREATE INDEX described_by_vector ON described (vector);

-- The model whose vectors a view has all of, and how many of its definitions are to have none.
CREATE TABLE described_views (
    view INTEGER PRIMARY KEY REFERENCES views ON DELETE CASCADE, model TEXT NOT NULL,
    left_out INTEGER NOT NULL
);
