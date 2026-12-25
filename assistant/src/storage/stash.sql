-- Owned items and quantities require explicit acceptance. Quotes, crafts and
-- receipts never write currency counts.
ALTER TABLE batches ADD COLUMN review TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(review));
ALTER TABLE owned ADD COLUMN source TEXT NOT NULL DEFAULT 'file';
CREATE INDEX owned_by_tab ON owned(league,tab COLLATE NOCASE,fingerprint);
CREATE TABLE currency_log(
    id INTEGER PRIMARY KEY AUTOINCREMENT, league TEXT NOT NULL,
    tab TEXT COLLATE NOCASE NOT NULL, code TEXT NOT NULL,
    quantity INTEGER NOT NULL CHECK(quantity BETWEEN 0 AND 999999999999),
    observed INTEGER NOT NULL, source TEXT NOT NULL
) STRICT;
CREATE INDEX latest_currency ON currency_log(league,tab,code,id);
