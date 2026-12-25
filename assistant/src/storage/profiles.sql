-- Remember matching reports across reimports and isolate equipment sets.
ALTER TABLE manual_items RENAME TO prior_reports;
CREATE TABLE manual_items(
    league TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE, item_set TEXT NOT NULL,
    slot TEXT NOT NULL, raw TEXT, previous TEXT, reported INTEGER NOT NULL,
    source TEXT NOT NULL, receipt INTEGER, confirmed INTEGER,
    PRIMARY KEY(league,name,item_set,slot),
    FOREIGN KEY(league,name) REFERENCES builds(league,name)
) STRICT;
INSERT INTO manual_items(league,name,item_set,slot,raw,previous,reported,source)
SELECT league,name,'',slot,raw,previous,reported,'manual' FROM prior_reports;
DROP TABLE prior_reports;
CREATE TABLE level_reports(
    league TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE,
    level INTEGER NOT NULL CHECK(level BETWEEN 1 AND 100), reported INTEGER NOT NULL,
    confirmed INTEGER, conflict INTEGER NOT NULL CHECK(conflict IN (0,1)),
    PRIMARY KEY(league,name), FOREIGN KEY(league,name) REFERENCES builds(league,name)
) STRICT;
CREATE TABLE profiles(
    league TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE,
    settings TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(settings)),
    notes TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(notes)),
    PRIMARY KEY(league,name), FOREIGN KEY(league,name) REFERENCES builds(league,name)
) STRICT;
CREATE TABLE journal(
    seq INTEGER PRIMARY KEY AUTOINCREMENT, league TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE,
    stamp INTEGER NOT NULL, event TEXT NOT NULL, changes TEXT NOT NULL CHECK(json_valid(changes)),
    FOREIGN KEY(league,name) REFERENCES builds(league,name)
) STRICT;
CREATE INDEX journal_by_build ON journal(league,name,seq);
-- Previous socket layouts are no longer available for reuse. Receipts retain both versions.
CREATE TABLE socket_versions(
    league TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE, fingerprint TEXT NOT NULL,
    replacement TEXT NOT NULL, stamp INTEGER NOT NULL,
    PRIMARY KEY(league,name,fingerprint),
    FOREIGN KEY(league,name) REFERENCES builds(league,name)
) STRICT;
CREATE TABLE purchases(
    id INTEGER PRIMARY KEY AUTOINCREMENT, league TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE,
    label TEXT NOT NULL, listing_id TEXT NOT NULL, fingerprint TEXT NOT NULL,
    raw TEXT NOT NULL, current_raw TEXT NOT NULL, ask TEXT NOT NULL CHECK(json_valid(ask)),
    paid TEXT NOT NULL CHECK(json_valid(paid)), observed INTEGER, recorded INTEGER NOT NULL,
    available INTEGER NOT NULL DEFAULT 1 CHECK(available IN (0,1)),
    UNIQUE(league,name,label,listing_id), UNIQUE(league,name,fingerprint),
    FOREIGN KEY(league,name) REFERENCES builds(league,name)
) STRICT;
CREATE TABLE purchased_versions(
    fingerprint TEXT NOT NULL, purchase INTEGER NOT NULL REFERENCES purchases(id),
    PRIMARY KEY(purchase,fingerprint)
) STRICT;
CREATE INDEX paid_item ON purchased_versions(fingerprint);
