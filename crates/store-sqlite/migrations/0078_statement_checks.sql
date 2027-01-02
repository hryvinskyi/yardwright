-- That somebody held a paragraph of a document against the code and found it true. paragraph is the digest of what
-- it says, and version_id the latest version of the document at that time. addresses is a JSON array of the
-- addresses of the code that it rests on, each with what was there, and left_out one of those it does not rest on.
-- forced_at is when the default branches were first seen to have that code, in the commits that forced_in names by
-- repository; both are NULL until then and never change after.
CREATE TABLE statement_checks (
    project_id INTEGER NOT NULL,
    id INTEGER NOT NULL,
    document_id INTEGER NOT NULL,
    paragraph TEXT NOT NULL,
    version_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    run TEXT,
    at INTEGER NOT NULL,
    said TEXT,
    addresses TEXT NOT NULL,
    left_out TEXT NOT NULL,
    forced_at INTEGER,
    forced_in TEXT,
    PRIMARY KEY (project_id, id),
    CHECK ((forced_at IS NULL) = (forced_in IS NULL)),
    FOREIGN KEY (project_id, document_id) REFERENCES documents (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, version_id) REFERENCES document_versions (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX statement_checks_of ON statement_checks (project_id, document_id, id);

CREATE INDEX statement_checks_waiting ON statement_checks (project_id, id) WHERE forced_at IS NULL;

-- A request that made a check, by its member and the key it came under, so that the same one repeated makes no
-- other. asked is the digest of all that was asked.
CREATE TABLE statement_sendings (
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    key TEXT NOT NULL,
    asked TEXT NOT NULL,
    check_id INTEGER NOT NULL,
    PRIMARY KEY (project_id, member_id, key),
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, check_id) REFERENCES statement_checks (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX statement_sendings_of ON statement_sendings (project_id, check_id);

-- An address in the text of a document that led somewhere in the code once, and where it led in the commit in which
-- this was first seen. Without it, one that leads nowhere could as well have never been an address.
CREATE TABLE statement_addresses (
    project_id INTEGER NOT NULL,
    document_id INTEGER NOT NULL,
    repo TEXT NOT NULL,
    written TEXT NOT NULL,
    path TEXT NOT NULL,
    symbol TEXT,
    "commit" TEXT NOT NULL,
    PRIMARY KEY (project_id, document_id, repo, written),
    FOREIGN KEY (project_id, document_id) REFERENCES documents (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;
