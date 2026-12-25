-- One-step sync Undo also reverses confirmations made by that sync.
-- Later manual corrections invalidate only their own saved confirmation.
CREATE TABLE undo_levels(
    league TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE,
    level INTEGER NOT NULL, reported INTEGER NOT NULL, confirmed INTEGER,
    conflict INTEGER NOT NULL, PRIMARY KEY(league,name),
    FOREIGN KEY(league,name) REFERENCES builds(league,name)
) STRICT;
CREATE TABLE undo_confirmations(
    league TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE,
    item_set TEXT NOT NULL, slot TEXT NOT NULL, confirmed INTEGER,
    PRIMARY KEY(league,name,item_set,slot),
    FOREIGN KEY(league,name) REFERENCES builds(league,name)
) STRICT;
