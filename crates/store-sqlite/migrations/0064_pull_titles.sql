-- The title of a pull request the forge read, on one line, by which it may name the issue it is for. NULL
-- for one last read before titles were kept, until it changes and is read again. The listings go on from
-- where they were: one that starts anew reads the open pull requests alone, and would never learn that one
-- was closed meanwhile.
ALTER TABLE tracker_forge_pulls ADD COLUMN title TEXT;
