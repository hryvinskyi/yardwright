-- What is made of the facts, and can be made of them again.

-- What is asked of a file as a whole, beside its text and much shorter.
CREATE TABLE outlines (
    facts INTEGER PRIMARY KEY REFERENCES facts ON DELETE CASCADE, shelf INTEGER NOT NULL,
    module TEXT NOT NULL, whole INTEGER NOT NULL, children TEXT, lines TEXT NOT NULL,
    language TEXT NOT NULL, grammar TEXT NOT NULL
);
CREATE INDEX outlines_by_module ON outlines (shelf, module);

-- `declaration` and, below, `reference` leave out what the other columns say.
CREATE TABLE declarations (
    id INTEGER PRIMARY KEY, facts INTEGER NOT NULL REFERENCES facts ON DELETE CASCADE,
    local INTEGER NOT NULL, shelf INTEGER NOT NULL, container INTEGER, start INTEGER NOT NULL,
    end INTEGER NOT NULL, name TEXT NOT NULL, qualified TEXT NOT NULL, signature BLOB NOT NULL,
    body BLOB NOT NULL, declaration TEXT NOT NULL,
    UNIQUE (facts, local)
);
CREATE INDEX declarations_by_name ON declarations (shelf, name, facts, local);
CREATE INDEX declarations_by_container ON declarations (facts, container, local);

CREATE TABLE refs (
    id INTEGER PRIMARY KEY, facts INTEGER NOT NULL REFERENCES facts ON DELETE CASCADE,
    local INTEGER NOT NULL, shelf INTEGER NOT NULL, source INTEGER, start INTEGER NOT NULL,
    end INTEGER NOT NULL, name TEXT NOT NULL, reference TEXT NOT NULL, UNIQUE (facts, local)
);
CREATE INDEX refs_by_name ON refs (shelf, name, facts, local);
CREATE INDEX refs_by_source ON refs (facts, source, local);

-- `place` counts the imports of a file in the order in which they stand there.
CREATE TABLE imports (
    facts INTEGER NOT NULL REFERENCES facts ON DELETE CASCADE, place INTEGER NOT NULL,
    import TEXT NOT NULL, PRIMARY KEY (facts, place)
) WITHOUT ROWID;

-- By which names something is found that is no declaration or reference of that name. `role` says
-- what is found, and `place` which one of the file.
CREATE TABLE leads (
    shelf INTEGER NOT NULL, role INTEGER NOT NULL, name TEXT NOT NULL,
    facts INTEGER NOT NULL REFERENCES facts ON DELETE CASCADE, place INTEGER NOT NULL,
    PRIMARY KEY (shelf, role, name, facts, place)
) WITHOUT ROWID;
CREATE INDEX leads_by_facts ON leads (facts);

CREATE TABLE gaps (
    facts INTEGER NOT NULL REFERENCES facts ON DELETE CASCADE, place INTEGER NOT NULL,
    start INTEGER, end INTEGER, gap TEXT NOT NULL, PRIMARY KEY (facts, place)
) WITHOUT ROWID;

-- The words of declarations by the id of each. The texts themselves are not kept.
CREATE VIRTUAL TABLE words USING fts5 (
    shelf, name, holders, kind, content = '', contentless_delete = 1,
    tokenize = "unicode61 remove_diacritics 0 tokenchars '_'"
);
CREATE TRIGGER words_go_with_declarations AFTER DELETE ON declarations BEGIN
    DELETE FROM words WHERE rowid = old.id;
END;

-- What was resolved, and what each resolution rests on. `told` says that the resolution itself names
-- it; the files it stands in and leads to are noted without that.
CREATE TABLE kept (
    id INTEGER PRIMARY KEY, view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE,
    file INTEGER NOT NULL, reference INTEGER NOT NULL, resolution TEXT NOT NULL,
    UNIQUE (view, file, reference)
);
CREATE TABLE grounds (
    id INTEGER PRIMARY KEY, view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE,
    used TEXT NOT NULL, UNIQUE (view, used)
);
CREATE TABLE kept_on (
    ground INTEGER NOT NULL REFERENCES grounds ON DELETE CASCADE,
    kept INTEGER NOT NULL REFERENCES kept ON DELETE CASCADE, told INTEGER NOT NULL,
    PRIMARY KEY (ground, kept)
) WITHOUT ROWID;
CREATE INDEX kept_on_by_kept ON kept_on (kept);
