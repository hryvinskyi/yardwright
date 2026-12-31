-- The list of runs tells the machine of each, so the index that it is read from alone holds it too.
DROP INDEX runs_by_member;
CREATE INDEX runs_by_member ON runs
    (project_id, member_id, state, held_up, turned_seq, started_at, reported_at, run, machine, host);
