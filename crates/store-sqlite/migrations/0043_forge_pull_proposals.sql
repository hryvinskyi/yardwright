-- Whether a pull request the forge read is a draft: opened, and not proposed for review yet; and
-- whether it was recorded on the claims whose work it proposes since it was last opened, which is
-- done once. One a claim recorded before is kept as recorded, whether the claim still does or not: its
-- holder named it, and is left alone from then on. Nobody asked yet which of those read before are
-- drafts, so each is kept as one until it is read again, and every open one is: the cursors of their
-- listings start anew.

ALTER TABLE tracker_forge_pulls ADD COLUMN draft INTEGER NOT NULL DEFAULT 1 CHECK (draft IN (0, 1));
ALTER TABLE tracker_forge_pulls ADD COLUMN recorded INTEGER NOT NULL DEFAULT 0
    CHECK (recorded IN (0, 1));

UPDATE tracker_forge_pulls SET recorded = 1
WHERE end_state IS NULL AND (project_id, repo || '#' || number) IN (
    SELECT events.project_id, named.value
    FROM events, json_each(events.payload, '$.prs') AS named
    WHERE events.kind = 'review_started'
);

DELETE FROM tracker_cursors WHERE source LIKE 'pulls %';

-- Whether yw works `review_more` of a claim in review out itself, since nobody said: more pull requests
-- follow while a repository the claim has a branch in has none among those recorded, and none whose
-- merge delivered its work. What the claims of before hold is kept as said by their holders.
ALTER TABLE claims ADD COLUMN review_reckoned INTEGER NOT NULL DEFAULT 0
    CHECK (review_reckoned IN (0, 1) AND (review_reckoned = 0 OR review_more IS NOT NULL));
