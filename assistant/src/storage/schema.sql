CREATE TABLE preferences(
    name TEXT PRIMARY KEY, body TEXT NOT NULL CHECK(json_valid(body))
) STRICT;
CREATE TABLE leagues(
    league TEXT PRIMARY KEY, last_used INTEGER NOT NULL
) STRICT;
CREATE TABLE drops(
    id INTEGER PRIMARY KEY AUTOINCREMENT, league TEXT NOT NULL, owner TEXT NOT NULL,
    fingerprint TEXT NOT NULL, name TEXT NOT NULL, base TEXT NOT NULL, rarity TEXT NOT NULL,
    item_level INTEGER, raw TEXT NOT NULL, observed INTEGER NOT NULL,
    details TEXT NOT NULL CHECK(json_valid(details)),
    UNIQUE(league,owner,fingerprint)
) STRICT;
CREATE INDEX drop_versions ON drops(league,owner,name,base,rarity,item_level,id);
CREATE INDEX recent_drops ON drops(league,owner,id);
CREATE TABLE reported_costs(
    before_id INTEGER NOT NULL REFERENCES drops(id), after_id INTEGER NOT NULL REFERENCES drops(id),
    ex INTEGER NOT NULL CHECK(ex>=0), stamp INTEGER NOT NULL, CHECK(before_id!=after_id)
) STRICT;
CREATE UNIQUE INDEX one_cost ON reported_costs(min(before_id,after_id),max(before_id,after_id));
CREATE TABLE observations(
    league TEXT NOT NULL, search_key TEXT NOT NULL, broader INTEGER NOT NULL CHECK(broader IN (0,1)),
    observed INTEGER NOT NULL, data TEXT NOT NULL CHECK(json_valid(data)),
    PRIMARY KEY(league,search_key,broader,observed)
) STRICT;
CREATE TABLE batches(
    id INTEGER PRIMARY KEY AUTOINCREMENT, league TEXT NOT NULL, tab TEXT NOT NULL, source TEXT NOT NULL,
    observed INTEGER NOT NULL, state TEXT NOT NULL, entries TEXT NOT NULL CHECK(json_valid(entries))
) STRICT;
CREATE TABLE owned(
    id INTEGER PRIMARY KEY AUTOINCREMENT, league TEXT NOT NULL, tab TEXT NOT NULL, fingerprint TEXT NOT NULL,
    raw TEXT NOT NULL, stamp INTEGER NOT NULL, UNIQUE(league,tab,fingerprint)
) STRICT;
CREATE INDEX owned_lookup ON owned(league,fingerprint);
CREATE TABLE estimates(
    league TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE, base TEXT NOT NULL COLLATE NOCASE,
    variant TEXT NOT NULL COLLATE NOCASE, corrupted INTEGER NOT NULL,
    kind TEXT NOT NULL, source TEXT NOT NULL, observed INTEGER NOT NULL,
    unit TEXT NOT NULL, amount REAL NOT NULL CHECK(amount>0), listing_count INTEGER,
    PRIMARY KEY(league,name,base,variant,corrupted,kind,source,observed,unit,amount)
) STRICT;
CREATE TABLE rates(
    league TEXT NOT NULL, unit TEXT NOT NULL, observed INTEGER NOT NULL,
    source TEXT NOT NULL, rate REAL NOT NULL CHECK(rate>0), route TEXT NOT NULL,
    PRIMARY KEY(league,unit,source,observed)
) STRICT;
