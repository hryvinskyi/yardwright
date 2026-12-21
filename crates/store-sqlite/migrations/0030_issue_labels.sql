-- A label action pins the proof and issue in its payload. Each item gets one action of a
-- given event per run, in a namespace separate from comment keys.
CREATE TABLE tracker_actions_0030 (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL,
    item_id INTEGER,
    target_repo TEXT,
    target_number INTEGER CHECK (target_number IS NULL OR target_number >= 1),
    comment_key TEXT,
    author_id INTEGER,
    kind TEXT NOT NULL CHECK (kind IN ('create_issue', 'set_fields', 'comment', 'close',
                                      'add_issue_label')),
    payload TEXT NOT NULL,
    login TEXT,
    state TEXT NOT NULL CHECK (state IN ('queued', 'held', 'running', 'done', 'failed', 'blocked',
                                         'cancelled', 'waiting_for_token', 'unknown')),
    attempts INTEGER NOT NULL CHECK (attempts >= 0),
    not_before INTEGER,
    last_error TEXT,
    result TEXT,
    version INTEGER NOT NULL CHECK (version >= 1),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    CHECK ((item_id IS NOT NULL AND target_repo IS NULL AND target_number IS NULL)
        OR (item_id IS NULL AND target_repo IS NOT NULL AND target_number IS NOT NULL)),
    CHECK (kind <> 'add_issue_label' OR (
        item_id IS NOT NULL AND author_id IS NOT NULL AND comment_key IS NULL
        AND json_type(payload, '$.run') IS 'text'
        AND json_type(payload, '$.event') IS 'text')),
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, author_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

INSERT INTO tracker_actions_0030 (id, project_id, item_id, target_repo, target_number,
    comment_key, author_id, kind, payload, login, state, attempts, not_before, last_error, result,
    version, created_at, updated_at)
SELECT id, project_id, item_id, target_repo, target_number, comment_key, author_id, kind, payload,
    login, state, attempts, not_before, last_error, result, version, created_at, updated_at
FROM tracker_actions;

-- Keep the highest number given out, including numbers whose rows have been deleted.
UPDATE sqlite_sequence
SET seq = max(seq, (SELECT seq FROM sqlite_sequence WHERE name = 'tracker_actions'))
WHERE name = 'tracker_actions_0030'
  AND EXISTS (SELECT 1 FROM sqlite_sequence WHERE name = 'tracker_actions');
INSERT INTO sqlite_sequence (name, seq)
SELECT 'tracker_actions_0030', seq FROM sqlite_sequence
WHERE name = 'tracker_actions'
  AND NOT EXISTS (SELECT 1 FROM sqlite_sequence WHERE name = 'tracker_actions_0030');

DROP TABLE tracker_actions;
ALTER TABLE tracker_actions_0030 RENAME TO tracker_actions;

CREATE INDEX tracker_actions_by_state ON tracker_actions (project_id, state, not_before);
CREATE INDEX tracker_actions_by_item ON tracker_actions (project_id, item_id, id);
CREATE INDEX tracker_actions_by_author ON tracker_actions (project_id, author_id, id);
CREATE INDEX tracker_actions_by_target
    ON tracker_actions (project_id, target_repo, target_number, id);
CREATE UNIQUE INDEX tracker_actions_by_key ON tracker_actions (project_id, comment_key)
    WHERE comment_key IS NOT NULL;
CREATE UNIQUE INDEX tracker_actions_by_label_event
    ON tracker_actions (project_id, item_id, json_extract(payload, '$.run'),
        json_extract(payload, '$.event'))
    WHERE kind = 'add_issue_label';
