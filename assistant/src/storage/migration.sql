-- Local receipts for an explicit, replayable import. Old UI metadata is
-- historical only and never authorizes an account, price or external action.
CREATE TABLE migration_runs(
    fingerprint TEXT PRIMARY KEY, applied INTEGER NOT NULL,
    receipt TEXT NOT NULL CHECK(json_valid(receipt))
) STRICT;
CREATE TABLE legacy_records(
    kind TEXT NOT NULL, identity TEXT NOT NULL, data TEXT NOT NULL CHECK(json_valid(data)),
    PRIMARY KEY(kind,identity)
) STRICT;
