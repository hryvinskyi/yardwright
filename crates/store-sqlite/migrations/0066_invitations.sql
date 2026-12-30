-- How a project looks to a reader: its name, NULL while it is shown by its slug, and its colour.
ALTER TABLE projects ADD COLUMN name TEXT;
ALTER TABLE projects ADD COLUMN colour TEXT NOT NULL DEFAULT 'gray';

-- That the project is to be deleted: when its time runs out, the admin who asked for it (NULL for the
-- operator), and since when its rows are being erased. All NULL while nobody asked.
ALTER TABLE projects ADD COLUMN ends_at INTEGER;
ALTER TABLE projects ADD COLUMN ends_by INTEGER CHECK (ends_by IS NULL OR ends_at IS NOT NULL);
ALTER TABLE projects ADD COLUMN erasing_since INTEGER
    CHECK (erasing_since IS NULL OR ends_at IS NOT NULL);

-- The hash of the key a token was asked for with, so that the same request sent again finds what it
-- made. NULL for a token no such request made.
ALTER TABLE tokens ADD COLUMN again_key TEXT;
CREATE UNIQUE INDEX tokens_by_again_key ON tokens (again_key) WHERE again_key IS NOT NULL;

-- An invitation into a project, its secret kept as a hash. made_by is NULL when the operator made it.
-- mailed_at stays when the address goes: how many were sent is counted by it. ended_at is when somebody
-- joined with it, who is used_by then, or when it was withdrawn.
CREATE TABLE invitations (
    project_id INTEGER NOT NULL REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED,
    id INTEGER NOT NULL,
    secret_hash TEXT NOT NULL UNIQUE,
    role TEXT NOT NULL,
    made_by INTEGER,
    made_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    mailed_at INTEGER,
    mailed_to TEXT,
    ended_at INTEGER,
    used_by INTEGER,
    PRIMARY KEY (project_id, id),
    CHECK (mailed_to IS NULL OR mailed_at IS NOT NULL),
    CHECK (used_by IS NULL OR ended_at IS NOT NULL),
    FOREIGN KEY (project_id, made_by) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, used_by) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

-- The browser sessions of a project, which no index began with: deleting a member or a token looks
-- for the sessions that name it.
CREATE INDEX ui_sessions_by_member ON ui_sessions (project_id, member_id);
