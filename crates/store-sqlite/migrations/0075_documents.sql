-- A document of a project's knowledge base. path is where it lies, or lay last when it is removed; path_key
-- and name_key are the path and its last part in the form in which they are compared. kind is note or file.
-- head is its latest version, which refers to the document: a reference back would close a circle.
CREATE TABLE documents (
    project_id INTEGER NOT NULL REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED,
    id INTEGER NOT NULL,
    path TEXT NOT NULL,
    path_key TEXT NOT NULL,
    name_key TEXT NOT NULL,
    kind TEXT NOT NULL,
    head INTEGER NOT NULL,
    removed_at INTEGER,
    PRIMARY KEY (project_id, id)
) STRICT;

-- One document at a time lies at a path.
CREATE UNIQUE INDEX documents_by_path ON documents (project_id, path_key) WHERE removed_at IS NULL;

CREATE INDEX documents_by_name ON documents (project_id, name_key);

-- What changed after a version, in the order of the changes.
CREATE INDEX documents_by_head ON documents (project_id, kind, head) WHERE removed_at IS NULL;

-- A path that a document has left. Links that name it are rewritten in every document up to the version
-- through, and is_rewriting is 1 while later ones are still to be looked through.
CREATE TABLE document_paths (
    project_id INTEGER NOT NULL,
    document_id INTEGER NOT NULL,
    path_key TEXT NOT NULL,
    path TEXT NOT NULL,
    name_key TEXT NOT NULL,
    moved_by INTEGER NOT NULL,
    through INTEGER NOT NULL,
    is_rewriting INTEGER NOT NULL CHECK (is_rewriting IN (0, 1)),
    PRIMARY KEY (project_id, document_id, path_key),
    FOREIGN KEY (project_id, document_id) REFERENCES documents (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, moved_by) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX document_paths_by_name ON document_paths (project_id, name_key);

CREATE INDEX document_paths_rewriting ON document_paths (project_id, through) WHERE is_rewriting = 1;

-- A link in document_id that still names the path which leads_to has left: its place can say no other.
CREATE TABLE document_links_left (
    project_id INTEGER NOT NULL,
    document_id INTEGER NOT NULL,
    leads_to INTEGER NOT NULL,
    path_key TEXT NOT NULL,
    PRIMARY KEY (project_id, document_id, leads_to, path_key),
    FOREIGN KEY (project_id, document_id) REFERENCES documents (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, leads_to) REFERENCES documents (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX document_links_left_to ON document_links_left (project_id, leads_to, path_key);

-- A version of a document. ordinal is its place among them, from 1 without a gap. authors is a JSON array of
-- {"member": id} and {"name": text}, and cause a JSON object. content is the SHA-256 of what the version
-- holds, NULL once that was erased, and size its length in bytes.
CREATE TABLE document_versions (
    project_id INTEGER NOT NULL,
    id INTEGER NOT NULL,
    document_id INTEGER NOT NULL,
    ordinal INTEGER NOT NULL,
    path TEXT NOT NULL,
    authors TEXT NOT NULL,
    run TEXT,
    cause TEXT NOT NULL,
    at INTEGER NOT NULL,
    content TEXT,
    size INTEGER NOT NULL,
    was_straightened INTEGER NOT NULL CHECK (was_straightened IN (0, 1)),
    PRIMARY KEY (project_id, id),
    UNIQUE (project_id, document_id, ordinal),
    FOREIGN KEY (project_id, document_id) REFERENCES documents (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX document_versions_by_content ON document_versions (project_id, content)
    WHERE content IS NOT NULL;

-- The text of a version of a note, plain or packed. A packed one is the whole text or, with is_whole 0, its
-- difference from the text of the next version that has one here. The latest is always plain.
CREATE TABLE document_texts (
    project_id INTEGER NOT NULL,
    document_id INTEGER NOT NULL,
    ordinal INTEGER NOT NULL,
    is_whole INTEGER NOT NULL CHECK (is_whole IN (0, 1)),
    plain TEXT,
    packed BLOB,
    PRIMARY KEY (project_id, document_id, ordinal),
    CHECK ((plain IS NULL) != (packed IS NULL)),
    CHECK (plain IS NULL OR is_whole = 1),
    FOREIGN KEY (project_id, document_id, ordinal)
        REFERENCES document_versions (project_id, document_id, ordinal) DEFERRABLE INITIALLY DEFERRED
) STRICT;

-- What waits to be packed, and the latest.
CREATE INDEX document_texts_plain ON document_texts (project_id, document_id, ordinal)
    WHERE plain IS NOT NULL;

-- A file that versions or open conflicts hold, once for all of them, by the SHA-256 of its content.
CREATE TABLE document_files (
    project_id INTEGER NOT NULL REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED,
    digest TEXT NOT NULL,
    size INTEGER NOT NULL,
    content BLOB NOT NULL,
    PRIMARY KEY (project_id, digest)
) STRICT;

-- An edition that is not in a document, made from the version made_from, against the place that the version
-- against has. editions is a JSON object, NULL once the conflict is settled; ending says how.
CREATE TABLE document_conflicts (
    project_id INTEGER NOT NULL,
    id INTEGER NOT NULL,
    document_id INTEGER NOT NULL,
    made_from INTEGER NOT NULL,
    against INTEGER NOT NULL,
    authors TEXT NOT NULL,
    run TEXT,
    at INTEGER NOT NULL,
    editions TEXT,
    ending TEXT,
    settled_by INTEGER,
    settled_at INTEGER,
    PRIMARY KEY (project_id, id),
    CHECK ((editions IS NULL) = (settled_at IS NOT NULL)),
    CHECK ((ending IS NULL) = (settled_at IS NULL)),
    CHECK ((settled_by IS NULL) = (settled_at IS NULL)),
    FOREIGN KEY (project_id, document_id) REFERENCES documents (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, made_from) REFERENCES document_versions (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, against) REFERENCES document_versions (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, settled_by) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX document_conflicts_open ON document_conflicts (project_id, id) WHERE settled_at IS NULL;

-- What a request to change a document did, by the key its member sent it under. asked is the SHA-256 of all
-- that it asked for, and conflicts a JSON array of the ids of those it left.
CREATE TABLE document_sendings (
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    key TEXT NOT NULL,
    asked TEXT NOT NULL,
    document_id INTEGER NOT NULL,
    version_id INTEGER NOT NULL,
    conflicts TEXT NOT NULL,
    PRIMARY KEY (project_id, member_id, key),
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, document_id) REFERENCES documents (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, version_id) REFERENCES document_versions (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;
