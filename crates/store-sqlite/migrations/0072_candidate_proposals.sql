-- A candidate put before those who may approve it. What was proposed is the JSON object `proposed`, which
-- never changes; the candidate's digest and the recipient stand beside it to be looked for. thread_id is the
-- conversation that tells of it, which may be gone.
--
-- state is waiting, approved or publishing while the proposal is open, and the way in which it closed after
-- that: declined, withdrawn, published or failed. ending is that end as a JSON object. said is the last the
-- program told: why it refused while the proposal is approved, what it began while it is publishing.
-- asked_until is until when a program that was allowed to ask may still work, and reference what the
-- accepted request is called where it was made. The hand is the process that leads the publication.
CREATE TABLE candidate_proposals (
    project_id INTEGER NOT NULL REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED,
    id INTEGER NOT NULL,
    candidate TEXT NOT NULL,
    recipient TEXT NOT NULL,
    proposed TEXT NOT NULL,
    made_by INTEGER NOT NULL,
    made_at INTEGER NOT NULL,
    thread_id INTEGER,
    state TEXT NOT NULL,
    approved_by INTEGER,
    approved_at INTEGER,
    said TEXT,
    asked_until INTEGER,
    reference TEXT,
    closed_by INTEGER,
    closed_at INTEGER,
    ending TEXT,
    hand TEXT,
    hand_by INTEGER,
    hand_host TEXT,
    hand_since INTEGER,
    hand_seen_at INTEGER,
    PRIMARY KEY (project_id, id),
    CHECK ((approved_by IS NULL) = (approved_at IS NULL)),
    CHECK ((state IN ('waiting', 'approved', 'publishing')) = (closed_at IS NULL)),
    CHECK ((closed_by IS NULL) = (closed_at IS NULL)),
    CHECK ((ending IS NULL) = (closed_at IS NULL)),
    FOREIGN KEY (project_id, made_by) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, approved_by) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, closed_by) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, hand_by) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

-- A candidate is proposed once at a time.
CREATE UNIQUE INDEX candidate_proposals_open ON candidate_proposals (project_id, candidate)
    WHERE closed_at IS NULL;

-- One publication at a time may have done something at a recipient.
CREATE UNIQUE INDEX candidate_proposals_publishing ON candidate_proposals (project_id, recipient)
    WHERE state = 'publishing';

-- What came of the publications to a recipient, the latest last.
CREATE INDEX candidate_proposals_closed
    ON candidate_proposals (project_id, recipient, state, closed_at, id)
    WHERE closed_at IS NOT NULL;
