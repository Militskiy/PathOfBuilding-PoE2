-- Local observations are append-only and independent of replaceable provider caches.
CREATE TABLE market_attempts(
    league TEXT PRIMARY KEY, ticket TEXT NOT NULL, started INTEGER NOT NULL,
    finished INTEGER, success INTEGER, failure TEXT, enabled INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TABLE market_feeds(
    league TEXT NOT NULL, category TEXT NOT NULL, provider TEXT NOT NULL,
    requested INTEGER NOT NULL, checked INTEGER, downloaded INTEGER,
    etag TEXT, expires INTEGER, count INTEGER NOT NULL, unpriced INTEGER NOT NULL,
    failure TEXT, PRIMARY KEY(league,category)
) STRICT;
CREATE TABLE market_pauses(
    provider TEXT PRIMARY KEY, resume INTEGER NOT NULL
) STRICT;
CREATE TABLE overview_prices(
    league TEXT NOT NULL, category TEXT NOT NULL,
    name TEXT COLLATE NOCASE NOT NULL, base TEXT COLLATE NOCASE NOT NULL,
    variant TEXT COLLATE NOCASE NOT NULL, corrupted INTEGER NOT NULL,
    kind TEXT NOT NULL, source TEXT NOT NULL, observed INTEGER NOT NULL,
    unit TEXT NOT NULL, amount REAL CHECK(amount IS NULL OR amount>0), listing_count INTEGER
) STRICT;
CREATE INDEX by_unique ON overview_prices(league,name,base,variant,corrupted);
CREATE VIEW unique_rows AS
    SELECT league,name,base,variant,corrupted,kind,source,observed,unit,amount,listing_count,NULL AS category
    FROM estimates UNION ALL
    SELECT league,name,base,variant,corrupted,kind,source,observed,unit,amount,listing_count,category
    FROM overview_prices;
-- Preserve the identity of a review even after a provider stops reporting it.
CREATE TABLE unique_reviews(
    league TEXT NOT NULL, search_key TEXT NOT NULL,
    name TEXT COLLATE NOCASE NOT NULL, base TEXT COLLATE NOCASE NOT NULL,
    variant TEXT COLLATE NOCASE NOT NULL, corrupted INTEGER, individual INTEGER NOT NULL,
    PRIMARY KEY(league,search_key)
) STRICT;
CREATE INDEX review_identity ON unique_reviews(league,name,base,variant,corrupted);
INSERT OR IGNORE INTO unique_reviews
    SELECT d.league,o.search_key,d.name,d.base,json_extract(d.details,'$.item.variant'),
           EXISTS(SELECT 1 FROM json_each(d.details,'$.item.restricted') WHERE value='Corrupted'),1
    FROM drops d JOIN observations o ON o.league=d.league AND o.search_key=json_extract(d.details,'$.search.key')
    WHERE d.rarity='Unique' AND json_extract(d.details,'$.item.variant') IS NOT NULL AND o.broader=0;
CREATE TABLE exchange_rows(
    league TEXT NOT NULL, category TEXT NOT NULL, code TEXT NOT NULL,
    details TEXT NOT NULL CHECK(json_valid(details)), PRIMARY KEY(league,category,code)
) STRICT;
CREATE INDEX by_code ON exchange_rows(league,code);
CREATE TABLE manual_quotes(
    league TEXT NOT NULL, code TEXT NOT NULL, name TEXT NOT NULL, observed INTEGER NOT NULL,
    buy REAL NOT NULL, sell REAL NOT NULL CHECK(sell>0 AND sell<=buy),
    PRIMARY KEY(league,code)
) STRICT;
CREATE TABLE reference_prices(
    league TEXT PRIMARY KEY, observed INTEGER NOT NULL, prices TEXT NOT NULL CHECK(json_valid(prices))
) STRICT;
CREATE INDEX estimates_lookup ON estimates(league,name,base,corrupted,variant);
CREATE INDEX rates_lookup ON rates(league,unit,observed);
