-- `source_key` is the key its author gave the sending of a message in a conversation that was there
-- already, unique in the project: the same sending, repeated after a lost answer, finds the message by
-- it. NULL for a message sent without one.
ALTER TABLE messages ADD COLUMN source_key TEXT;
CREATE UNIQUE INDEX messages_by_source_key ON messages (project_id, source_key)
    WHERE source_key IS NOT NULL;
