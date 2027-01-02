-- The words of a shelf stand in a full-text table of its own, words_<id>.
CREATE TABLE shelves (
    -- A number is not given twice, so that the table of words of a new shelf is never an old one.
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE
) STRICT;

CREATE TABLE documents (
    id INTEGER PRIMARY KEY,
    shelf INTEGER NOT NULL REFERENCES shelves (id),
    document INTEGER NOT NULL,
    path TEXT NOT NULL,
    label TEXT NOT NULL,
    weight REAL NOT NULL,
    cut INTEGER NOT NULL,
    text BLOB NOT NULL CHECK (length(text) = 32),
    UNIQUE (shelf, document)
) STRICT;

CREATE TABLE sections (
    id INTEGER PRIMARY KEY,
    document INTEGER NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
    start INTEGER NOT NULL,
    until INTEGER NOT NULL,
    opening INTEGER NOT NULL REFERENCES openings (id)
) STRICT;
CREATE INDEX sections_by_document ON sections (document);
CREATE INDEX sections_by_opening ON sections (opening);

-- What a vector is made of. Sections of one shelf that begin alike have one. Shelves share none: a vector that
-- is there at once would say that another shelf has the same text.
CREATE TABLE openings (
    id INTEGER PRIMARY KEY,
    shelf INTEGER NOT NULL REFERENCES shelves (id),
    words TEXT NOT NULL,
    UNIQUE (shelf, words)
) STRICT;

CREATE TABLE vectors (
    opening INTEGER NOT NULL REFERENCES openings (id) ON DELETE CASCADE,
    model TEXT NOT NULL,
    -- Empty for a vector without a direction, which is close to nothing.
    numbers BLOB NOT NULL,
    PRIMARY KEY (opening, model)
) STRICT, WITHOUT ROWID;

-- The names by which a document links to others.
CREATE TABLE links (
    document INTEGER NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    PRIMARY KEY (document, name)
) STRICT, WITHOUT ROWID;
CREATE INDEX links_by_name ON links (name);
