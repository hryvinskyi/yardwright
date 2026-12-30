-- What was published, and what is on its way.

-- The build whose view of the code it is, when it is of one.
ALTER TABLE views ADD COLUMN build TEXT;

-- A view that is being made of packs, and how far that is. Nobody can read the view by a key before it
-- has another name, and then it has no row here.
CREATE TABLE arrivals (
    view INTEGER PRIMARY KEY REFERENCES views ON DELETE CASCADE, manifest TEXT NOT NULL,
    requirements TEXT NOT NULL, bytes INTEGER NOT NULL, progress TEXT NOT NULL
);

-- The packs of an arrival that have a place, deflated.
CREATE TABLE arrived (
    view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE, kind TEXT NOT NULL,
    place INTEGER NOT NULL, digest BLOB NOT NULL, rows INTEGER NOT NULL, text BLOB NOT NULL,
    PRIMARY KEY (view, kind, place)
);

-- The facts and texts that the files of a view name. Those of an arrival stay on the shelf for it,
-- since its publisher was told that they are there. The files of a view that has arrived hold their
-- facts themselves, so that only its texts are here.
CREATE TABLE named (
    view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE, kind TEXT NOT NULL,
    digest BLOB NOT NULL, PRIMARY KEY (view, kind, digest)
) WITHOUT ROWID;
CREATE INDEX named_by_digest ON named (digest, kind);

-- Parts of facts and texts of which others did not arrive yet, deflated.
CREATE TABLE parts (
    view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE, kind TEXT NOT NULL,
    digest BLOB NOT NULL, part INTEGER NOT NULL, parts INTEGER NOT NULL, text BLOB NOT NULL,
    PRIMARY KEY (view, kind, digest, part)
);

-- The texts of files, each once on its shelf, deflated.
CREATE TABLE texts (
    id INTEGER PRIMARY KEY, shelf INTEGER NOT NULL REFERENCES shelves, digest BLOB NOT NULL,
    text BLOB NOT NULL, UNIQUE (shelf, digest)
);

-- `view` is what has arrived, for as long as the publication is open.
CREATE TABLE publications (
    id INTEGER PRIMARY KEY, shelf INTEGER NOT NULL REFERENCES shelves, name BLOB NOT NULL,
    publisher TEXT NOT NULL, content BLOB NOT NULL, attempt INTEGER NOT NULL,
    announced TEXT NOT NULL, state TEXT NOT NULL, faults TEXT NOT NULL, begun INTEGER NOT NULL,
    touched INTEGER NOT NULL, view INTEGER REFERENCES views ON DELETE SET NULL,
    UNIQUE (shelf, name)
);
CREATE INDEX publications_by_view ON publications (view);

-- `generation` and `moved` are the pointer, and `last` is the highest number that was ever given.
-- `used` is when somebody last published as the target or went back, even when it moved nothing.
CREATE TABLE targets (
    id INTEGER PRIMARY KEY, shelf INTEGER NOT NULL REFERENCES shelves, target TEXT NOT NULL,
    generation INTEGER NOT NULL, moved INTEGER NOT NULL, last INTEGER NOT NULL,
    used INTEGER NOT NULL, UNIQUE (shelf, target)
);

-- A generation goes with its view.
CREATE TABLE generations (
    target INTEGER NOT NULL REFERENCES targets, number INTEGER NOT NULL,
    view INTEGER NOT NULL UNIQUE REFERENCES views ON DELETE CASCADE, content BLOB NOT NULL,
    base TEXT, files INTEGER NOT NULL, bytes INTEGER NOT NULL, coverage TEXT NOT NULL,
    texts INTEGER NOT NULL, leased INTEGER, PRIMARY KEY (target, number)
);
CREATE TABLE moves (
    target INTEGER NOT NULL, moved INTEGER NOT NULL, generation INTEGER NOT NULL,
    publisher TEXT NOT NULL, at INTEGER NOT NULL, replaced TEXT, out_of_order INTEGER NOT NULL,
    back INTEGER NOT NULL, PRIMARY KEY (target, moved),
    FOREIGN KEY (target, generation) REFERENCES generations ON DELETE CASCADE
);
CREATE INDEX moves_by_generation ON moves (target, generation);
