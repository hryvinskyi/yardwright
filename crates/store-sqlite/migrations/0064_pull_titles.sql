-- The title of a pull request the forge read, on one line, by which it may name the issue it is for. NULL
-- for one last read before titles were kept, until it is read again; every open one is, since the
-- cursors of their listings start anew.
ALTER TABLE tracker_forge_pulls ADD COLUMN title TEXT;

DELETE FROM tracker_cursors WHERE source LIKE 'pulls %';
