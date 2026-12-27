-- `source_key` is the key its author gave the sending that started a conversation, unique in the
-- project: the same sending, repeated after a lost answer, finds the conversation by it. NULL for a
-- conversation started without one.
ALTER TABLE threads ADD COLUMN source_key TEXT;
CREATE UNIQUE INDEX threads_by_source_key ON threads (project_id, source_key)
    WHERE source_key IS NOT NULL;
