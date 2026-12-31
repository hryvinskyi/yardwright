-- Of a plain file only the words are read, and so they are of a file whose program outside gave out. Such a
-- file may hold any secret: its facts leave the words out and name its text by a digest. An older layout
-- has facts that do neither. They go with every view that holds them, and are made anew when their files
-- are read again.
CREATE TEMP TABLE plain AS SELECT o.facts AS id FROM outlines o
    WHERE o.language = 'text' OR EXISTS (SELECT 1 FROM gaps g
        WHERE g.facts = o.facts AND json_extract(g.gap, '$.reason') = 'adapter_failed');

-- What is on its way may have such facts in parts that nobody can read yet. Its publisher begins again,
-- and is not told that something is published which goes here.
DELETE FROM publications;
DELETE FROM views WHERE id IN (SELECT view FROM arrivals UNION SELECT view FROM parts);
DELETE FROM views WHERE id IN (SELECT f.view FROM plain p JOIN files f ON f.facts = p.id);

-- A target whose generation went names nothing, so its earlier ones go as well.
DELETE FROM views WHERE id IN (SELECT g.view FROM generations g JOIN targets t ON t.id = g.target
    WHERE NOT EXISTS (SELECT 1 FROM generations n
        WHERE n.target = t.id AND n.number = t.generation));
DELETE FROM targets WHERE NOT EXISTS (SELECT 1 FROM generations g WHERE g.target = targets.id);

DELETE FROM facts WHERE id IN (SELECT id FROM plain);
DROP TABLE plain;

-- The whole texts of such files were only in the views that went.
DELETE FROM texts WHERE NOT EXISTS (SELECT 1 FROM named n JOIN views v ON v.id = n.view
    WHERE n.digest = texts.digest AND n.kind = 'texts' AND v.shelf = texts.shelf);
