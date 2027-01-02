-- A note that somebody had open to write into it together with others. state is its text as it was in the
-- version through, with what Yjs knows of it. lineage is another one whenever the state was begun anew: nothing
-- written into the former one fits. gathered is the number of the last edit that is in the state, and writer the
-- number under which yw itself wrote into it last.
CREATE TABLE document_live (
    project_id INTEGER NOT NULL,
    document_id INTEGER NOT NULL,
    lineage INTEGER NOT NULL,
    through INTEGER NOT NULL,
    gathered INTEGER NOT NULL,
    writer INTEGER NOT NULL,
    state BLOB NOT NULL,
    PRIMARY KEY (project_id, document_id),
    FOREIGN KEY (project_id, document_id) REFERENCES documents (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, through) REFERENCES document_versions (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

-- What was written into such a note and is in no version of it yet, in the order of the numbers.
CREATE TABLE document_live_edits (
    project_id INTEGER NOT NULL,
    document_id INTEGER NOT NULL,
    number INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    at INTEGER NOT NULL,
    change BLOB NOT NULL,
    PRIMARY KEY (project_id, document_id, number),
    FOREIGN KEY (project_id, document_id) REFERENCES document_live (project_id, document_id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;
