-- What was read, parsed or given, and would have to be had again if it were lost.

CREATE TABLE shelves (
    id INTEGER PRIMARY KEY, project TEXT NOT NULL, repository TEXT NOT NULL,
    UNIQUE (project, repository)
);

-- The facts of files, each once on its shelf, as their canonical text.
CREATE TABLE facts (
    id INTEGER PRIMARY KEY, shelf INTEGER NOT NULL REFERENCES shelves, digest BLOB NOT NULL,
    text BLOB NOT NULL, UNIQUE (shelf, digest)
);

-- What this store itself saw an extractor make of a content. Facts that came from elsewhere are not
-- in it: nothing proves that they are those of the content.
CREATE TABLE parsed (
    shelf INTEGER NOT NULL REFERENCES shelves, path TEXT NOT NULL, content BLOB NOT NULL,
    language TEXT NOT NULL, facts_version INTEGER NOT NULL, grammar TEXT NOT NULL,
    facts INTEGER NOT NULL REFERENCES facts ON DELETE CASCADE,
    PRIMARY KEY (shelf, path, content, language, facts_version, grammar)
) WITHOUT ROWID;
CREATE INDEX parsed_by_facts ON parsed (facts);

-- `change` is another number after every write to the view. An id is never used again, so a view that
-- was deleted and made anew is another one.
CREATE TABLE views (
    id INTEGER PRIMARY KEY AUTOINCREMENT, shelf INTEGER NOT NULL REFERENCES shelves,
    name TEXT NOT NULL, change INTEGER NOT NULL, revision TEXT NOT NULL, layer TEXT NOT NULL,
    snapshot BLOB NOT NULL, built_at TEXT, facts_version INTEGER NOT NULL, grammars TEXT NOT NULL,
    selection INTEGER NOT NULL, resolver INTEGER NOT NULL, unread INTEGER NOT NULL,
    last TEXT NOT NULL, UNIQUE (shelf, name)
);

-- The packages of a view, and what documents say of its interfaces, each in the order in which they were
-- told.
CREATE TABLE view_rows (
    view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE, kind TEXT NOT NULL,
    place INTEGER NOT NULL, row TEXT NOT NULL, PRIMARY KEY (view, kind, place)
) WITHOUT ROWID;

-- The ids of the files of a view are in the order of their paths. `lent` says that the facts are the
-- word of a base.
CREATE TABLE files (
    view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE, id INTEGER NOT NULL,
    path TEXT NOT NULL, stamp TEXT NOT NULL, content BLOB NOT NULL, size INTEGER NOT NULL,
    language TEXT NOT NULL, facts INTEGER NOT NULL REFERENCES facts, lent INTEGER NOT NULL,
    conditions TEXT NOT NULL, PRIMARY KEY (view, id), UNIQUE (view, path)
) WITHOUT ROWID;
CREATE INDEX files_by_facts ON files (facts, view);

CREATE TABLE view_gaps (
    view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE, place INTEGER NOT NULL,
    path TEXT, start INTEGER, end INTEGER, gap TEXT NOT NULL, PRIMARY KEY (view, place)
) WITHOUT ROWID;

-- The files that evidence speaks of, by the facts in which its ids have their meaning. `file` is the
-- file of the view while it has these facts, and null while it has not.
CREATE TABLE bound_files (
    id INTEGER PRIMARY KEY, view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE,
    path TEXT NOT NULL, facts BLOB NOT NULL, file INTEGER, UNIQUE (view, path, facts)
);
CREATE INDEX bound_files_by_file ON bound_files (view, file);

CREATE TABLE witnesses (
    id INTEGER PRIMARY KEY, view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE,
    name TEXT NOT NULL, source TEXT NOT NULL, revision TEXT NOT NULL, UNIQUE (view, name)
);
-- The files that a witness looked at, with or without a binding in them.
CREATE TABLE covered (
    witness INTEGER NOT NULL REFERENCES witnesses ON DELETE CASCADE,
    file INTEGER NOT NULL REFERENCES bound_files ON DELETE CASCADE, PRIMARY KEY (witness, file)
) WITHOUT ROWID;
CREATE INDEX covered_by_file ON covered (file);
-- The files that the artifact before covered and this one does not, whether or not the view has them.
CREATE TABLE lost (
    witness INTEGER NOT NULL REFERENCES witnesses ON DELETE CASCADE, path TEXT NOT NULL,
    PRIMARY KEY (witness, path)
) WITHOUT ROWID;
CREATE TABLE bindings (
    reference_file INTEGER NOT NULL REFERENCES bound_files ON DELETE CASCADE,
    reference INTEGER NOT NULL, witness INTEGER NOT NULL REFERENCES witnesses ON DELETE CASCADE,
    target_file INTEGER NOT NULL REFERENCES bound_files ON DELETE CASCADE, target INTEGER NOT NULL,
    PRIMARY KEY (reference_file, reference, witness, target_file, target)
) WITHOUT ROWID;
CREATE INDEX bindings_by_target ON bindings (target_file, target);
CREATE INDEX bindings_by_witness ON bindings (witness);
-- The bindings that lead outside the repository, and the declarations there, each of them once. They
-- stand apart so that a row of `bindings` holds five numbers and nothing else.
CREATE TABLE outsides (
    id INTEGER PRIMARY KEY, view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE,
    target TEXT NOT NULL, UNIQUE (view, target)
);
CREATE TABLE bindings_outside (
    reference_file INTEGER NOT NULL REFERENCES bound_files ON DELETE CASCADE,
    reference INTEGER NOT NULL, witness INTEGER NOT NULL REFERENCES witnesses ON DELETE CASCADE,
    outside INTEGER NOT NULL REFERENCES outsides ON DELETE CASCADE,
    PRIMARY KEY (reference_file, reference, witness, outside)
) WITHOUT ROWID;
CREATE INDEX bindings_outside_by_witness ON bindings_outside (witness);
CREATE INDEX bindings_outside_by_outside ON bindings_outside (outside);

CREATE TABLE reports (
    id INTEGER PRIMARY KEY, view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE,
    digest BLOB NOT NULL, revision TEXT NOT NULL, UNIQUE (view, digest)
);
-- `place` counts what a report saw of one declaration, without a hole.
CREATE TABLE observations (
    report INTEGER NOT NULL REFERENCES reports ON DELETE CASCADE,
    target_file INTEGER NOT NULL REFERENCES bound_files ON DELETE CASCADE, target INTEGER NOT NULL,
    place INTEGER NOT NULL, test TEXT, result TEXT NOT NULL,
    PRIMARY KEY (report, target_file, target, place)
) WITHOUT ROWID;
CREATE INDEX observations_by_target ON observations (target_file, target);
