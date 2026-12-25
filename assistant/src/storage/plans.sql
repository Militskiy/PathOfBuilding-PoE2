CREATE TABLE searches(
    league TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE, label TEXT NOT NULL,
    payload TEXT NOT NULL CHECK(json_valid(payload)), revision INTEGER NOT NULL CHECK(revision>0), updated INTEGER NOT NULL,
    PRIMARY KEY(league,name,label), FOREIGN KEY(league,name) REFERENCES builds(league,name)
) STRICT;
