# Importing an earlier assistant database

The desktop never scans for an old installation. Migration requires an explicit source and a separate, non-nested data home. Leave the old folder where it is. This release has been tested with synthetic copies only. Never run these examples on player data during development.

## Preview first

Use a synthetic legacy directory containing `assistant.sqlite3`. If SQLite is using write-ahead logging, the WAL belongs with the main file. The importer copies regular files through file handles, reads twice and compares the complete input inventory and hashes. SQLite opens only the private temporary copy and rebuilds its shared-memory index there. A hot rollback journal, unsupported schema, broken reference or changed source stops the operation. For a changing source, finish the other writer's work and review a new preview.

```powershell
$native = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
$preview = & $app --home $native migrate --from $legacy | ConvertFrom-Json
$preview.report
$preview.report.counts
$preview.report.converted
$preview.report.warnings
```

The preview makes no changes to the source or new home. It rehearses normalization in temporary storage. Check league membership, source and converted counts, conditional warnings, companion count and WAL size. A source fingerprint covers the main file, WAL and eligible companion files. A checkpoint or time-dependent source update can change that fingerprint.

## Apply and verify

For a player migration obtain an explicit request and verify a restorable backup first. Use a fresh home if possible. Supply the reviewed fingerprint to reject a change between preview and import.

```powershell
$id = $preview.report.fingerprint
$result = & $app --home $native migrate --from $legacy --apply --expected $id | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Migration failed' }
$backup = Join-Path $native "v1/migrations/$id/optimizer.sqlite3"
if ((Get-FileHash -LiteralPath $backup -Algorithm SHA256).Hash -ne $result.sha256) { throw 'Backup mismatch' }
& $app --home $native migrate --status
& $app --home $native show Sample --league Practice
& $app --home $native purchases Sample --league Practice
& $app --home $native currency --league Second
```

The importer strips known sensitive keys, credentials and installation paths from optional metadata before writing any native rows. A sensitive marker in a required field blocks preview and application. The app creates a verified, normalized recovery copy under `v1/migrations/<fingerprint>` before inserting player rows into `v1/optimizer.sqlite3`. This is a private backup of the converted records. Keep the original and its own backup for the complete earlier format. Never publish a home, receipt, raw report or backup.

- Character names are scoped by league. The importer preserves active and inactive XML sets, manual gear and level overlays, valid one-step Undo state, history, profile preferences, receipt references and IDs. A stale restoration point is historical only. An edit made after import protects the new state from an old restoration.
- Loot versions retain owner, league, recorded grade, timestamp, relationship and reported spend. Pending stash entries stay pending. Unknown quantities stay unknown. Wallet corrections and purchases remain separate.
- Saved plans retain offers, costs, overrides and review times. Invalid links are removed and affected offers require a new review. Previous observations, estimates, completed trades and user quotes remain distinct. A separately stored catalog is restored if the destination has no index.
- Explicit companion support covers loot rules, desktop skill preferences, safe roster summaries, league rate snapshots and loot-price observations. Historical roster entries and bookmarks cannot authorize a session. Account credentials, installation settings, automatic file links, portable app configuration, token caches and active provider leases are excluded.

## Recovery

Use `migrate --status` to see verification and application state. The write phase locks the migration directory and inserts records, sequence counters and a receipt in one SQLite transaction. Existing IDs cannot be silently reassigned. Overlap rolls back the import. Repeating an applied fingerprint returns `already applied`. A separate catalog copy completes after commit and never replaces an existing index.

```powershell
& $app --home $native migrate --resume $id --apply
```

Resume uses the verified backup in the selected home, even when the source has since changed. If no verified copy was staged, repeat the preview first. If a checksum fails, preserve that home for diagnosis and restart from a known good source into a separate home. A hash detects accidental corruption. Treat the home as trusted local storage and never accept a replacement receipt from an untrusted source.

Run `cargo test --manifest-path assistant/Cargo.toml --locked --lib migration::` from the repository root. The tests hold a live WAL writer, simulate failures during insertion and after commit, exercise receipt verification and Undo, inspect private sentinel exclusion, and cover ID conflicts, incompatible schemas and cross-owner records.
