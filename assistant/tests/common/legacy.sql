-- Original assistant storage layout, used only for synthetic recovery tests.
CREATE TABLE characters(
    name TEXT COLLATE NOCASE, league TEXT COLLATE NOCASE, state TEXT NOT NULL,
    PRIMARY KEY(name, league));
CREATE TABLE history(
    seq INTEGER PRIMARY KEY, name TEXT COLLATE NOCASE, league TEXT COLLATE NOCASE,
    stamp TEXT, event TEXT, changes TEXT, gear TEXT);
CREATE TABLE searches(
    name TEXT COLLATE NOCASE, league TEXT COLLATE NOCASE, label TEXT, payload TEXT,
    PRIMARY KEY(name, league, label));
CREATE TABLE stash_batches(
    id INTEGER PRIMARY KEY AUTOINCREMENT, league TEXT COLLATE NOCASE, tab TEXT COLLATE NOCASE,
    source TEXT, created TEXT, entries TEXT);
CREATE TABLE stash_items(
    id INTEGER PRIMARY KEY AUTOINCREMENT, league TEXT COLLATE NOCASE, tab TEXT COLLATE NOCASE,
    source TEXT, observed TEXT, fingerprint TEXT, item TEXT, slots TEXT,
    UNIQUE(league, tab, fingerprint));
CREATE TABLE currency_log(
    id INTEGER PRIMARY KEY AUTOINCREMENT, league TEXT COLLATE NOCASE, tab TEXT COLLATE NOCASE,
    code TEXT, quantity INTEGER NOT NULL CHECK(quantity >= 0),
    observed TEXT, source TEXT);
CREATE INDEX currency_totals ON currency_log(league, tab, code, id);
CREATE TABLE loot_versions(
    id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT COLLATE NOCASE NOT NULL,
    league TEXT COLLATE NOCASE NOT NULL, fingerprint TEXT NOT NULL,
    item TEXT NOT NULL, details TEXT NOT NULL, UNIQUE(name, league, fingerprint));
CREATE INDEX loot_by_character ON loot_versions(name, league, id);
CREATE TABLE loot_spend(
    before_id INTEGER NOT NULL REFERENCES loot_versions(id),
    after_id INTEGER NOT NULL REFERENCES loot_versions(id),
    spent_ex INTEGER NOT NULL CHECK(spent_ex >= 0), stamp TEXT NOT NULL,
    CHECK(before_id <> after_id));
CREATE UNIQUE INDEX loot_pair
    ON loot_spend(min(before_id, after_id), max(before_id, after_id));
CREATE TABLE purchases(
    id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT COLLATE NOCASE NOT NULL,
    league TEXT COLLATE NOCASE NOT NULL, label TEXT NOT NULL, listing_id TEXT NOT NULL,
    fingerprint TEXT NOT NULL, item TEXT NOT NULL, ask TEXT NOT NULL, paid TEXT NOT NULL,
    observed TEXT NOT NULL, recorded TEXT NOT NULL, available INTEGER NOT NULL DEFAULT 1,
    current_item TEXT, UNIQUE(name, league, label, listing_id), UNIQUE(name, league, fingerprint));
CREATE TABLE build_restore(name text collate nocase, league text collate nocase, previous text not null, applied text not null,primary key(name,league));
