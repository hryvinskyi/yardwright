-- Which documents somebody has looked at as their text is here, for each kind of looking.
CREATE TABLE looked (
    document INTEGER NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    PRIMARY KEY (document, kind)
) STRICT, WITHOUT ROWID;

CREATE TABLE findings (
    document INTEGER NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    nth INTEGER NOT NULL,
    -- The text in which it was found.
    text BLOB NOT NULL CHECK (length(text) = 32),
    rank INTEGER NOT NULL,
    since INTEGER NOT NULL,
    said TEXT NOT NULL,
    PRIMARY KEY (document, kind, nth)
) STRICT, WITHOUT ROWID;
