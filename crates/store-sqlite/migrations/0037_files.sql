-- The files attached to items and to the notes on them. A file whose place is `draft` was sent for a
-- note that is not written yet, and only its author sees it. `upload_key` is the client's name for
-- one sending, by which a sending repeated after a lost answer finds the file it stored.
CREATE TABLE item_files (
    project_id INTEGER NOT NULL,
    id INTEGER NOT NULL,
    item_id INTEGER NOT NULL,
    place TEXT NOT NULL CHECK (place IN ('item', 'note', 'draft')),
    note_id INTEGER,
    name TEXT NOT NULL,
    kind TEXT NOT NULL,
    size INTEGER NOT NULL CHECK (size > 0),
    author INTEGER NOT NULL,
    at INTEGER NOT NULL,
    upload_key TEXT NOT NULL,
    PRIMARY KEY (project_id, id),
    UNIQUE (project_id, author, upload_key),
    CHECK ((place = 'note') = (note_id IS NOT NULL)),
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, note_id) REFERENCES item_notes (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, author) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;
CREATE INDEX item_files_by_item ON item_files (project_id, item_id);
CREATE INDEX item_files_by_note ON item_files (project_id, note_id);

-- What the files hold, apart from what is told of them, so that a list of files reads no content.
-- The table keeps its rowid: in a table without one a long row would lie among the keys.
CREATE TABLE file_contents (
    project_id INTEGER NOT NULL,
    file_id INTEGER NOT NULL,
    content BLOB NOT NULL,
    PRIMARY KEY (project_id, file_id),
    FOREIGN KEY (project_id, file_id) REFERENCES item_files (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;
