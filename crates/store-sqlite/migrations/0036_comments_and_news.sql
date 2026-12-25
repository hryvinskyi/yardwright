-- When the author of a note last changed what it says; none for a note that says what was first
-- written.
ALTER TABLE item_notes ADD COLUMN edited_at INTEGER;

-- A note about a value of the tracker's board that the project does not list gets the key such a note
-- is written under, which tells that nobody wrote it by hand. An item can have several about one
-- field, so the note's id ends the key.
UPDATE item_notes
SET source_key = 'board-row:' || item_id || ':' || told.field || ':' || id
FROM (SELECT 'severity' AS field UNION ALL SELECT 'module' UNION ALL SELECT 'environment'
    UNION ALL SELECT 'work type') told
WHERE source_key IS NULL
    AND text LIKE 'The board shows ' || told.field || ' "%" for this item, which the project does not '
        || 'list, so yw left the item''s ' || told.field || ' empty.';

-- What members say of a note with one press. A member gives each reaction to a note once, and a note
-- that is deleted takes its reactions with it.
CREATE TABLE note_reactions (
    project_id INTEGER NOT NULL,
    note_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    reaction TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (project_id, note_id, member_id, reaction),
    FOREIGN KEY (project_id, note_id) REFERENCES item_notes (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

-- The items a member follows. A row with `following` 0 remembers that they ended it, so that what
-- they do to the item later does not begin it again. `since` is the newest event of the project
-- when the follow began, none when there was no event: what happened up to it is no news.
CREATE TABLE item_followers (
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    item_id INTEGER NOT NULL,
    following INTEGER NOT NULL CHECK (following IN (0, 1)),
    since INTEGER,
    PRIMARY KEY (project_id, member_id, item_id),
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT, WITHOUT ROWID;

-- Whether an event is news of the items it names, and the member whose act it is, none for what no
-- member did; both are written with the event. What happened before this is news to nobody, as every
-- follow begins later.
ALTER TABLE event_items ADD COLUMN news INTEGER NOT NULL DEFAULT 0 CHECK (news IN (0, 1));
ALTER TABLE event_items ADD COLUMN done_by INTEGER;

-- What a member read of the news: every event up to `through`, and single events above it. An
-- event may be removed from the log, so neither refers to one.
CREATE TABLE news_read (
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    through INTEGER NOT NULL,
    PRIMARY KEY (project_id, member_id),
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT, WITHOUT ROWID;
CREATE TABLE news_opened (
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    event_id INTEGER NOT NULL,
    PRIMARY KEY (project_id, member_id, event_id),
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT, WITHOUT ROWID;

-- From this moment on, whoever holds an item follows it, and so does whoever made an open one by
-- hand: it has no import key, and no reference but one yw gave it when it published it. Nobody who
-- left the project does, and no integration.
INSERT INTO item_followers (project_id, member_id, item_id, following, since)
SELECT own.project_id, own.member_id, own.item_id, 1,
    (SELECT MAX(e.id) FROM events e WHERE e.project_id = own.project_id)
FROM (
    SELECT project_id, member_id, item_id FROM claims
    UNION
    SELECT i.project_id, i.created_by, i.id FROM items i
    WHERE i.status IN ('open', 'claimed') AND i.import_key IS NULL
        AND (i.external_ref IS NULL OR EXISTS (
            SELECT 1 FROM event_items n JOIN events e ON e.id = n.event_id
            WHERE n.project_id = i.project_id AND n.item_id = i.id AND e.kind = 'item_published'))
) own
JOIN members m ON m.project_id = own.project_id AND m.id = own.member_id
WHERE m.removed_at IS NULL AND m.role <> 'importer';
