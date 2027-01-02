-- Every document in the order of its latest version, files and removed ones too: what an index of them goes on
-- from.
CREATE INDEX documents_by_change ON documents (project_id, head);
