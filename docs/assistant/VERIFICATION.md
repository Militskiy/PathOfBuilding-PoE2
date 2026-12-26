# Verification and delivery

Use isolated temporary homes, synthetic builds, a fake clock and deterministic network fixtures. Exercise the real calculator whenever a test asserts a measured gain. A test double can verify UI behavior or error handling. Label it accordingly. No test should need the player's login, game client, clipboard, private settings, live listings or character database.

## Milestone gates

### 0 · Checkout and documentation

- Record the actual fork and upstream commits, clean starting state and active toolchain. Check the upstream license and every reused asset or dependency. Inventory the reference commands including shortcuts, report fields and saved-data formats.
- Run the applicable baseline checks from the clone's instructions. Log unavailable tools and an alternative check. Establish ignore rules before producing private files. Check that no existing work was overwritten.

### 1 · Engine

- Load synthetic XML in native Rust with bundled LuaJIT. Use the same binary for two different supported packs. Record the host hash, engine revisions, sample skill and before/after stats. On the reference revisions the Ranger has 71 life, a +30 life swap gives 101, and restoration gives 71. Verify repeated calls and no state leakage across characters.
- Reject an incompatible adapter, malformed archive, wrong signature, altered content and interrupted activation. Verify the last good revision and saved build after each rejection. Cover an active calculation during update, a restart and an explicit rollback.
- Measure local pack creation, transfer if applicable, integrity checking, extraction, cold initialization, validation, switch, first result, warm batches and rollback separately. State the run count and machine. Do not equate local startup with download time.

### 2 · Loot and history

- Feed a fake clipboard containing unrelated text, duplicates, a changed version and recognizable items. Prove one filtered read per request, zero on startup or supplied input, no personal text in logs, idempotent replay and no persistent changes in private mode. Ensure a missing league is resolved before the read.
- Include the normal item-level 73 Greatsword, an unpriced rare, a high-value off-build unique and salvageable gear. Check grade, action, price confidence, range and link separately. Test a valid standout, overlapping spreads and an unknown conversion. Verify optional searches are suppressed appropriately.
- Compare cold and warm timings for the same eight-item synthetic batch with the engine absent and the network blocked. Track input-to-first-table median and p95 over repeated trials. Compare with the legacy local path on the same machine. Confirm no dependency on account or engine startup.

### 3 · Account, sync and gear

- Test accepted, denied, expired and cancelled consent, bad callback state, repeated callbacks, occupied port, failed refresh, throttling and sign-out. Verify redaction by inspecting test artifacts. Verify offline behavior with OAuth disabled or missing. Keep live login verification an explicit player action.
- Restart with a synthetic saved sign-in and **Sync last character on launch** off, then on. Expect one selected character request without a roster fetch only when enabled and linked. Include a newer build, a namesake in another league, a changed target during download, a rejected import, a local build and a signed-out restart. Keep Quick Loot on its own league and verify both the saved data and Undo.
- Exercise same-name characters across leagues, a roster-only higher level, wrong account, missing fields, same-level item changes, changed selection during download and a complete update. Include jewels, weapon-set nodes, an alternate set, support gems and a synthetic Maligaro's Perfection arm. Verify save/reload and Undo. Malformed imports must leave the previous snapshot and undo point intact.
- Compare both legal ring positions, empty slots, required attributes and skill changes. Show a movement-speed gain on boots and a lost unique effect. At 87% uncapped cold resistance with a 75% cap, removing 23 leaves 64. The replacement needs 11 to cap. Assert socket-free comparisons on both sides and separate equipped totals.

### 4 · Market

- Exercise a stale cache at 25 hours, a new local day under 24 hours, concurrent requests, private checks, conditional refresh, partial failure and manual retry. Assert the displayed age uses the last successful observation.
- Filter for Headhunter as letters arrive. At a synthetic 300 Ex per Divine, 1 Divine outranks 100 Ex. Test mixed units, missing rates, stack quantities, quote inversion, the 325 Ex midpoint, and original asks surviving conversion.
- Decode every generated trade URL in automated tests. Verify the league, **Instant Buyout** mode, relevant filters, item level and default absence of a ceiling. Cover wider variants, future windows, saved offers, edits and final rechecks. Reject non-buyout links. Distinguish an unavailable source, an empty search and an unverified link.

### 5 · Compatibility and migration

- Exercise all 17 affordable synthetic glove offers in exhaustive mode, including a useful candidate with a poor preliminary score. Test cheaper variants, repeated ring searches, unknown prices, owned gear, a protected rune, failed simulations, a fully affixed rare and a level 65 to 75 plan. Prove the source build and wallet remain unchanged.
- Create a synthetic legacy SQLite database and companion preferences under an isolated path. Include multiple leagues, manual edits, inactive equipment sets, history, saved plans, evidence, undo records and balances. Use separate versioned storage in the new app. Make migration opt-in with a preview, a consistent read-only source snapshot, backup, transactional destination and recovery. Account for SQLite WAL state.
- Compare record counts, IDs, relationships, timestamps, league ownership, equipment and semantic outputs before and after. Run twice. Interrupt and resume. Reject incompatible schemas safely. Never import tokens or portable-app settings. Real player migration requires an explicit request and a verified backup.

### 6 · Release

From the repository root, test the Rust workspace with `cargo fmt --manifest-path assistant/Cargo.toml --all --check`, `cargo check --manifest-path assistant/Cargo.toml --locked --all-targets` and `cargo test --manifest-path assistant/Cargo.toml --locked --workspace` after establishing the lockfile. Include focused regression cases. For shared Lua changes, follow the fork's test guidance from its root, including `docker compose run --rm busted-tests` when available. Run `git diff --check` and audit new untracked files too.

Render all nine screens and the sign-in, sync, cache, error and recovery states offscreen with synthetic data. Review narrow windows, long names, high DPI, keyboard navigation, empty states and late replies. Verify a refresh does not steal focus or reset the selected league.

Build a local Windows x64 release. Test a clean extracted package outside the checkout with no external PoB2, Python, Git, Lua installation, EE2, developer PATH or source tree. Exercise offline first launch, sample calculations, upgrade, recovery and restart. Inspect the distribution allowlist, notices, file hashes and logs. Exclude personal data, build caches, machine paths, credentials and development signing material. Report exactly what passed, what was skipped, what remains blocked and how to reproduce it.

### 7 · Crafting

Use [the planner guide](CRAFTING.md) for the item schema, choices and pinned source revisions. Work offline in a synthetic home. The following focused commands run from the assistant directory. Keep the signed pack and a current catalog home available for the integration checks.

```powershell
$env:POB2_TEST_PACK = (Resolve-Path "$bin/baseline.pack").Path
$env:POB2_TEST_CATALOG_HOME = $data
cargo test --locked --offline --lib -- craft::planner desktop::crafting --nocapture --test-threads=1
cargo test --locked --offline --test calculator -- --nocapture
cargo run --locked --offline --release --example craft_bench
cargo run --locked --offline --release --example quick_bench -- "$bin/poe2-optimizer.exe"
```

- Import the three files in `fixtures/crafting`. The item level 73 Greatsword has five blocked tiers and keeps its 25% implicit. The level 82 version admits all six. Complete the scripted observations, including a failed opening and one charged replacement, then stay on the same sword. Verify no spend or mutation on an invalid observation, unknown rule, stale response, cancelled request or Undo.
- Require the level 73 Magic boots to reach 80 and 90 Life at illustrative prices of 6 and 15 ex. Confirm the worst roll of 100 refutes 110. Reprice the proof without changing its outcomes. Remove a branch, change a keeper or substitute a new catalog and require failure. Check a ring, reserved slots and a variable-roll continuation. Cover every ordinary one-step rarity upgrade result.
- Rebuild all estimates from tier IDs and the eligible denominator. Require 81 ordinary outcomes and 100 / 59,675 for T1 speed on the five-affix example. Check both models, side filters, a blocked tier, special slot counts, lower-level exceptions, unsupported bases, unknown rolls and missing quotes. Verify weights and [catalog changes](CRAFTING.md#patch-review-and-reproducing-the-tables) independently.
- Count 10,000 paths per model including failures, pauses and budget exhaustion. Count the complete cost of each compound operation. Use explicit prices for replacements. Withhold an unknown finish cost and verify a run cannot add a receipt.
- Check low and high roll swaps on a disposable saved build, including the socket-free delta. Run [offscreen checks](BUILD.md#render-and-review-the-desktop) at several sizes. Confirm the original shortcuts and page order, the new Crafting shortcut and navigation from the four source pages.
- In the [clean-package tests](DELIVERY.md#clean-install-and-upgrade-tests), exercise the packaged solver, synthetic local comparison and seeded rehearsal. Check app and engine updates independently. Compare the database before and after the read-only commands and both rollbacks. Repeat the eight-drop Quick Loot benchmark against the prior build.
