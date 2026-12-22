-- Only a confirmed member channel can be opted in. A new confirmation asks for a new opt-in.
CREATE TABLE run_question_opt_ins (
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('email', 'telegram')),
    PRIMARY KEY (project_id, member_id, kind),
    FOREIGN KEY (project_id, member_id, kind)
        REFERENCES notify_channels (project_id, member_id, kind) ON DELETE CASCADE
) STRICT;

-- The attempt and reply addressability of one active hold on one confirmed channel.
CREATE TABLE run_question_deliveries (
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    hold_id INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('email', 'telegram')),
    confirmed_at INTEGER NOT NULL,
    attempts INTEGER NOT NULL CHECK (attempts BETWEEN 0 AND 4294967295),
    next_try INTEGER NOT NULL,
    sent INTEGER NOT NULL CHECK (sent IN (0, 1)),
    bot_id INTEGER CHECK (bot_id IS NULL OR bot_id > 0),
    message_id INTEGER CHECK (message_id IS NULL OR (kind = 'telegram' AND sent = 1 AND message_id > 0)),
    CHECK ((bot_id IS NULL) = (message_id IS NULL)),
    PRIMARY KEY (project_id, member_id, hold_id, kind),
    FOREIGN KEY (project_id, member_id, kind)
        REFERENCES run_question_opt_ins (project_id, member_id, kind) ON DELETE CASCADE,
    FOREIGN KEY (project_id, hold_id)
        REFERENCES item_holds (project_id, id) ON DELETE CASCADE
) STRICT;

CREATE INDEX run_question_deliveries_by_hold ON run_question_deliveries (project_id, hold_id);
CREATE UNIQUE INDEX run_question_deliveries_reply
    ON run_question_deliveries (project_id, member_id, confirmed_at, bot_id, message_id)
    WHERE message_id IS NOT NULL AND kind = 'telegram';

-- Successful sends count towards the shared notification limit even after the hold is lifted.
CREATE TABLE run_question_send_times (
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('email', 'telegram')),
    sent_at INTEGER NOT NULL,
    FOREIGN KEY (project_id, member_id)
        REFERENCES members (project_id, id) ON DELETE CASCADE
) STRICT;

CREATE INDEX run_question_send_times_by_member
    ON run_question_send_times (project_id, member_id, kind, sent_at);
CREATE INDEX run_question_send_times_by_age
    ON run_question_send_times (project_id, sent_at);

CREATE TRIGGER run_question_sent_new AFTER INSERT ON run_question_deliveries
WHEN NEW.sent = 1
BEGIN
    INSERT INTO run_question_send_times (project_id, member_id, kind, sent_at)
        VALUES (NEW.project_id, NEW.member_id, NEW.kind, NEW.next_try);
END;

CREATE TRIGGER run_question_sent_existing AFTER UPDATE OF sent ON run_question_deliveries
WHEN OLD.sent = 0 AND NEW.sent = 1
BEGIN
    INSERT INTO run_question_send_times (project_id, member_id, kind, sent_at)
        VALUES (NEW.project_id, NEW.member_id, NEW.kind, NEW.next_try);
END;

CREATE TRIGGER run_question_channel_changed AFTER UPDATE ON notify_channels
WHEN OLD.state IS NOT NEW.state
    OR OLD.address IS NOT NEW.address
    OR OLD.at IS NOT NEW.at
    OR OLD.created_at IS NOT NEW.created_at
BEGIN
    DELETE FROM run_question_opt_ins
        WHERE project_id = OLD.project_id AND member_id = OLD.member_id AND kind = OLD.kind;
END;

CREATE TRIGGER run_question_member_removed AFTER UPDATE OF removed_at ON members
WHEN OLD.removed_at IS NULL AND NEW.removed_at IS NOT NULL
BEGIN
    DELETE FROM run_question_opt_ins
        WHERE project_id = OLD.project_id AND member_id = OLD.id;
    DELETE FROM run_question_send_times
        WHERE project_id = OLD.project_id AND member_id = OLD.id;
END;

CREATE TRIGGER run_question_hold_replaced AFTER UPDATE ON item_holds
WHEN OLD.kind IS NOT NEW.kind OR OLD.set_by IS NOT NEW.set_by OR OLD.source_key IS NOT NEW.source_key
BEGIN
    DELETE FROM run_question_deliveries
        WHERE project_id = OLD.project_id AND hold_id = OLD.id;
END;
