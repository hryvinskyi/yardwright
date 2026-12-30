-- The steps to a first run that a member took. A step taken stays taken: the row of a machine that listens
-- goes when it stops, and what it showed does not go with it.
CREATE TABLE first_steps (
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    step TEXT NOT NULL,
    PRIMARY KEY (project_id, member_id, step),
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT, WITHOUT ROWID;

-- What the members did before. A run in one of these states, or with a story, had a pull request.
INSERT INTO first_steps (project_id, member_id, step)
SELECT DISTINCT project_id, member_id, step
FROM runs, (SELECT 'agent_ready' AS step UNION ALL SELECT 'pull_request')
WHERE story IS NOT NULL OR state IN ('waiting_for_ci', 'waiting_for_person', 'merged', 'rejected');

INSERT INTO first_steps (project_id, member_id, step)
SELECT DISTINCT project_id, member_id, 'listens' FROM run_listeners;

-- Whoever has a run, a listener or a session of anything but a browser has a client that signed in.
INSERT INTO first_steps (project_id, member_id, step)
SELECT project_id, member_id, 'signed_in' FROM runs
UNION
SELECT project_id, member_id, 'signed_in' FROM run_listeners
UNION
SELECT s.project_id, s.member_id, 'signed_in'
FROM sessions s JOIN members m ON m.project_id = s.project_id AND m.id = s.member_id
WHERE s.agent <> 'browser' AND m.role <> 'importer';
