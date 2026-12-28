-- The labels of each project, known by their names, and the items each of them is on. An item's label
-- follows the project's when that gets another name, and goes with it when it is deleted.
CREATE TABLE labels (
    project_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    colour TEXT NOT NULL,
    PRIMARY KEY (project_id, name),
    FOREIGN KEY (project_id) REFERENCES projects (id) DEFERRABLE INITIALLY DEFERRED
) STRICT, WITHOUT ROWID;
CREATE TABLE item_labels (
    project_id INTEGER NOT NULL,
    item_id INTEGER NOT NULL,
    label TEXT NOT NULL,
    PRIMARY KEY (project_id, item_id, label),
    FOREIGN KEY (project_id, item_id) REFERENCES items (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, label) REFERENCES labels (project_id, name)
        ON UPDATE CASCADE ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED
) STRICT, WITHOUT ROWID;
CREATE INDEX item_labels_by_label ON item_labels (project_id, label);
