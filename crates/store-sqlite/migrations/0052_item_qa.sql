-- What the last check of each item's work came to, as a member told it. The hold it put on the item
-- for a person is one of `item_holds`, and it goes from there when somebody lifts it: the number is
-- kept here all the same.
CREATE TABLE item_qa (
    project_id INTEGER NOT NULL,
    item_id INTEGER NOT NULL,
    qa_result TEXT NOT NULL CHECK (qa_result IN ('passed', 'failed', 'blocked')),
    qa_commit TEXT,
    qa_summary TEXT NOT NULL,
    qa_needs_person TEXT,
    qa_hold INTEGER,
    qa_told_by INTEGER NOT NULL,
    qa_told_at INTEGER NOT NULL,
    qa_went_back INTEGER NOT NULL CHECK (qa_went_back IN (0, 1)),
    PRIMARY KEY (project_id, item_id),
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, qa_told_by) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT, WITHOUT ROWID;
