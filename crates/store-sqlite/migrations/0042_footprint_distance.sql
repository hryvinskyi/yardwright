-- How far a claim's branch and its base went apart, in commits: how many the branch has and the
-- base does not (`ahead`), and the other way round (`behind`). Both or neither: a footprint
-- measured before, or by an integration that does not say, has none.

ALTER TABLE footprints ADD COLUMN ahead INTEGER CHECK (ahead >= 0);
ALTER TABLE footprints ADD COLUMN behind INTEGER
    CHECK (behind >= 0 AND (behind IS NULL) = (ahead IS NULL));
