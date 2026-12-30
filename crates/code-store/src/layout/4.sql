-- What stands where in a file, squeezed. It is read of far more files than all of their facts are.
CREATE TABLE skeletons (
    facts INTEGER PRIMARY KEY REFERENCES facts ON DELETE CASCADE, skeleton BLOB NOT NULL
);

-- What the reader of a kind of documents made of a text, deflated. `id` tells the last ones.
CREATE TABLE documents (
    id INTEGER PRIMARY KEY, shelf INTEGER NOT NULL REFERENCES shelves ON DELETE CASCADE,
    path TEXT NOT NULL, content BLOB NOT NULL, reader TEXT NOT NULL, said BLOB NOT NULL,
    UNIQUE (shelf, path, content, reader)
);
