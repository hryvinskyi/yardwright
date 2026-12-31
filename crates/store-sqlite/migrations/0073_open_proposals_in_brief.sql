-- Every page tells which open proposals wait for whoever looks. This holds all that takes, so that what they
-- propose, which can be long, is not read for it. closed_at is empty in every entry: without it SQLite would
-- read the row to see that.
CREATE INDEX candidate_proposals_open_in_brief ON candidate_proposals
    (project_id, id, candidate, recipient, made_by, made_at, state, approved_by, approved_at, closed_at)
    WHERE closed_at IS NULL;
