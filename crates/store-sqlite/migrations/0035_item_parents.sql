-- The item an item is part of, in the same project; none for an item on its own. The parent is an
-- item the project has when it is set, and items are never deleted. That no item is part of an item
-- under it is decided before the write, in the transaction that writes.
ALTER TABLE items ADD COLUMN parent INTEGER CHECK (parent <> id);

CREATE INDEX items_by_parent ON items (project_id, parent) WHERE parent IS NOT NULL;
