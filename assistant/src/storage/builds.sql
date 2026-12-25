CREATE TABLE builds(
    league TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE,
    revision INTEGER NOT NULL CHECK(revision>0), synced INTEGER NOT NULL,
    body TEXT NOT NULL CHECK(json_valid(body)),
    undo TEXT CHECK(undo IS NULL OR json_valid(undo)), undo_at INTEGER,
    PRIMARY KEY(league,name)
) STRICT;
CREATE TABLE manual_items(
    league TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE, slot TEXT NOT NULL,
    raw TEXT, previous TEXT, reported INTEGER NOT NULL, conflict INTEGER NOT NULL CHECK(conflict IN (0,1)),
    PRIMARY KEY(league,name,slot),
    FOREIGN KEY(league,name) REFERENCES builds(league,name)
) STRICT;
