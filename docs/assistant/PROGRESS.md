# Implementation log

## Fork repository

[PoE2 Optimizer](https://github.com/Militskiy/PoE2-Optimizer) uses `main` for development. The portable guide and the HTTP user agent link to the fork homepage. The revisions below identify the same source trees in the published history. The calculator stays pinned to the original fork and upstream revisions.

## Sync on launch · 26 December 2026

The `feature/launch-sync` worktree started from the tested Account page at `4cd45e52`. **Sync last character on launch** in Account starts off. The app remembers the last explicit saved selection by league and name. A matching saved sign-in can refresh that one character in the background. Quick Loot keeps its own league. A late save rechecks the setting and selection inside the same transaction as the character and Undo.

The keyboard check used an isolated profile, a simulated renewable login and the signed calculator. A restart renewed the login and requested only the selected character, even with a newer build and a namesake in another league. Disabled sync, a local build, a different login and sign-out made no character requests. A rejected import and cancellation left the database byte-identical. Changing the selection in another window prevented a late update. The 0.1.5 Windows package passed the six-file check and opened and closed twice on a private desktop.

Formatting, the locked all-target check, Clippy with warnings denied and 154 regular tests passed. The signed calculator passed in debug and release. Separate checks exercised a disposable Windows credential and 50 rounds of baseline, swap and restore. The renderer produced 65 views, including Account at 724 × 480 and high DPI.

The local upgrade test paired the original 0.1.4 source at `d0edd58e` with 0.1.5 using independent disposable calculator and application keys. Both packages used the same baseline. The alternate pack identified `4cd45e52` and reused all 1,293 verified inputs. Upgrade, rollback, damaged selection recovery and reinstallation preserved the synthetic database. No live GGG requests or published packages were involved.

## Account page · 26 December 2026

The `feature/account-tab` worktree started from `d0edd58e` with 153 passing Windows tests. Version 0.1.5 adds **Account** on Alt+9 and retains Alt+1 through Alt+8. Account works before league selection and owns sign-in, roster, preview, offline sample, saved character selection, sync, details and Undo. Upgrade Check and the optional Crafting comparison use that selection. Returning from Account can replay the same saved drops even if newer drops arrived.

The signed calculator and synthetic Windows keyboard workflow passed. Saved login renewal, one-character sync, a rejected import, both ring positions, Undo and sign-out were checked at 724 × 480. Comparing the boots in Crafting after sign-out left the database byte-identical. The offline package test verified all six files and the nine-page inventory. Ten desktop and crafting checks produced 65 offscreen views. Used disposable homes and independent test keys. No real account, clipboard, shared Lua or generated game data was involved.

## PoE2 Optimizer 0.1.4

26 December 2026. Starting revision `7bc5a5cb1db65cecc362197ca17bcfe96b7469e6`. Windows branding and binary target in `7ac710f966683fd207a3b7a5c2d7867d8b991a13`, signed package in `d4899a9110fccfbc8ddd487f9c7e51113ec7b09c`. The library stays `pob2_optimizer`. The window title does not select a profile. This build has no eframe persistence feature and loads preferences from SQLite.

- Windows x64, Rust 1.100.0 GNU. Formatting, locked all-target checks, Clippy with warnings denied and 153 regular tests passed before and after the rename. The signed calculator passed in debug and release, including a separate 150-calculation endurance run. Ten focused desktop and crafting checks produced 62 synthetic views. Reviewed all eight pages and representative narrow, scaled, consent and recovery views.
- Tested the [first upgrade](DELIVERY.md#first-upgrade-from-poe2-assistant) with a rebuilt 0.1.3 and a fresh 0.1.4 extraction. Each launcher refused the other's signed filename. The default and explicit homes retained the build, loot, rules, SQLite application ID and schema. Read-only comparisons left the database byte-identical. Both versions read a subsequent preference edit. The fake credential store passed restart, rotation and stale-window checks.
- [Portable tests](DELIVERY.md#clean-install-and-upgrade-tests) passed synthetic sync and all four isolated checks, including visible Windows titles, 0.1.4 to disposable 0.1.5 and back, calculator switching and rollback, interrupted activation and changed files. Both pinned calculator versions returned 71, 101 and 71 Life and Spark. The pack audit rejected malformed, untrusted, altered and incompatible inputs. The offline eight-drop cold medians over 25 trials were 98.75 ms before and 98.03 ms after.
- Docker was unavailable. The [standalone Lua checks](BUILD.md#baseline-checks) reproduced the [same three order-dependent failures](#upstream-lua-checks-on-windows) in both runs. Each reported 1,345 successes with no errors. Separate processes passed all 93 item-tab, 46 skill-tab and 1,209 remaining cases on both revisions. The upstream engine and generated data stayed unchanged.
- Only synthetic profiles and temporary signing keys were used. The optional Windows credential write test, live services, full external market catalog, production signing and public distribution were excluded. The [fork workflow](DEVELOPMENT.md) describes the local verification required alongside CI.

## 2026-12-25 · M0 · Baseline

- Fork baseline at `c14083d742bdd069946ae201381389bbcf9848dd`. Its parent is upstream dev `cce19dded62c037ef570ebbcb7080dc18adb83cb`, checked with ls-remote. Local branch `assistant/native-desktop` from origin/dev. A clean sparse checkout at the same fork tip permits development during the full history download.
- Verified release references `fe64d19f40608af7595d4a737441c7651aa33e2f` (0.27.0) and `e149e23ace8f0af29a50b385d0703c28b3b74701` (0.28.0). No changes to upstream Lua or generated data. Read the upstream instructions, glossary, architecture, licence and closest import, comparison and equipment cases.
- Added the roadmap and feature, verification, engine and GGG guides to docs/assistant, linked from the fork README. Added the capability matrix, build notes, scoped instructions and ignore rules. The original interface contains seven pages. Preserve the reference's original eclipse, crest, font fallback and charcoal/gold theme. Replace Markdown parsing at the UI boundary with typed results.
- Used a disposable source allowlist, isolated homes and five reference test modules (character import, quick loot, exchange, market speed, loadout). Python 3.12.1, 81 cases in 7.743 s, 71 passed, 0 failed, 10 optional Lua tests skipped. No original project writes, account traffic or clipboard access. The old working directory had 116 status entries. The reference result applies only to that copy.
- Eight synthetic Practice blades, saved local asks, offline, record, Markdown table, 25 trials on a Windows x64 AMD family 26 host with 16 logical processors. Reference cold process median 229.397 ms, p95 238.994 ms. Warm CLI call median 25.622 ms, p95 32.533 ms. Includes database and formatting, excludes restoring the seed. Repeat in M2.
- Rust and Cargo 1.100.0 GNU, Git 2.33.1.windows.1, MinGW-w64 and Docker Compose 2.23.3. Git diff check passed at checkout. Docker daemon pipe absent, so Busted could not start. Use the actual headless sources in the Windows worker as an additional independent check.
- [GGG guidelines](https://www.pathofexile.com/developer/docs) still report new registrations paused. No product registration supplied. Keep live sign-in unavailable and verify via synthetic responses. [Economy guidance](https://poe.ninja/docs/api) recommends a caching proxy for desktop clients. No direct end-user fan-out.
- Next gate is the embedded calculator and safe pack switching. Package only allowlisted source inputs and their notices. The setup prompt, reference map and feasibility lab stay out of distribution.

### M0 review

**Standards** — One finding. Clarified root-relative native test commands to match upstream guidance. Ignore tests cover private settings, databases, keys and build output.

**Spec** — Two findings. Split shortcuts and their intended tests in the inventory and recorded the isolated baseline invocation and timing procedure. Confirm the full clone again at integration.

## 2026-12-25 · M1 · Native engine

- The initial full transfer failed with an HTTP/2 stream cancellation. Git removed the incomplete folder. Retried from the verified origin over HTTP/1.1 using blob filtering, then disabled sparse checkout. Confirmed 10,455 ancestors including the original fork tip, a non-shallow clone and all 2,388 current paths materialized after M0. Older blobs can be retrieved on demand. The local milestone branch advances by reviewed fast-forward only. Upstream is read-only. Source and licence files for both release tags matched Git tree object identities after CRLF normalization (1,288 and 1,299 respectively).
- New files in assistant include Cargo.toml, Cargo.lock, src/pack.rs, src/build.rs, src/engine/, engine/host.lua, engine/bridge.lua, scripts/New-EnginePack.ps1, examples/pack.rs, synthetic fixtures and engine tests. The Rust host embeds mlua 0.12.3 with LuaJIT 2.1.1794386141. The source loader replaces disk and socket access with a verified memory map. No licensed upstream data or generated scripts were modified. The bridge adapts the supplied assistant's reimport and calculation logic. The pack omits the upstream account and updater modules. [Build and test commands](BUILD.md) use MinGW-w64 and MSYS make.
- M1 uses the M0 source pins, bridge schema 1 and tree 1_0. The fork pack SHA-256 with this disposable trust key is `01a5e9a3bdd4672bff7467b85545ea61bcadfb05f4679849475a64e6969bf33d`. Three consecutive cached builds reused 1,293 files and reproduced all 6,930,218 bytes. Median assembly and signing 536.35 ms on the M0 machine, separate from readback. Local files only. No download time was measured.
- Early checks caught a missing manifest write and an attempt to start the original updater. Addressed both. Repeated calculations failed at batch 19 under the 1 GiB limit because upstream desktop garbage collection was delayed until 400%. With an earlier collection threshold and a high-water check the same limit held through 50 batches of three real calculations. An unsupported XML revision reproduced stale output before the compatibility guard. The worker now rejects bad builds and discards a failed Lua state.
- Seven standard Rust cases passed. One opt-in stress case was run separately with a signed dev pack and passed in 25.08 s. Format, all-target check, Clippy with warnings denied and staged whitespace checks passed. Docker remained unavailable. No shared Lua changes were needed.

### M1 review

**Standards** — Four findings and one simplification. Verify imported equipment identities, read the current tree declaration from GameVersions and cross-check at runtime, distinguish missing modules from syntax failures, and attach typed validation data. Removed the redundant planning flag.

**Spec** — Five findings. Reject unsupported and malformed XML without poisoning the next request. Exercise a Windows share lock on the actual atomic commit and reopen the saved selection. Validate the first import and reimport with a shared inactive item, Unicode set title and configuration. Stamp measurements with calculator source, pack digest, bridge and build revision. The broader account and equipment matrix belongs to M3.

### Three end-to-end trials

Unchanged x64 host SHA-256 `232c041ec72eba313ee7c8ce3530a04ad776cbe6727349cf5bb01592a0d6d0a0`. The two release packs returned 71 → 101 → 71 life, 0.47984375 Blade of Night DPS on the unchanged Ranger and a separately imported level 47 Spark character. The dev baseline passed the same control and reload checks. No external runtime on PATH.

| Pack | Verification ms | In-memory extraction ms | Cold Lua init ms | First batch ms | Warm batch ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| 0.27.0 | 6.65 | 75.05 | 1685.11 | 372.50 | 425.32 |
| 0.28.0 | 6.44 | 76.43 | 1660.45 | 375.72 | 449.50 |

All figures are local medians. A batch contains three calculations. Warm values are medians of seven batches per trial. Installation staged in 188.96 ms, validated in 3785.23 ms and committed in 3.15 ms. Recovery validated in 3461.00 ms and committed in 3.65 ms. The old worker ran 10, 10, 10 batches during installation in the three trials. Each trial rejected malformed, wrongly signed, altered and intentionally broken packs, rejected an interrupted activation, reopened the previous valid selection, rolled back and preserved the original XML. Next gate is the offline league-only desktop and loot history.

## 2026-12-25 · M2 · Offline drops

Based on M1 `ad2fd0f0e4ff86b7241e595c957ecb3aa43d864a`. Implemented the egui shell, Windows history reader, direct Rust CLI, item parser, rules, trade filters, evidence, tables, history and versioned SQLite storage under assistant. Existing PoB2 code remains unchanged. Reused the reference's original artwork and the 36 item rule sets. Bundled the Exiled Exchange 2 attribution alongside the filter adapter. No external overlay or listing requests. Windows history is available only through the requested input mode. No live clipboard, sign-in or browser actions were tested.

### Standards

Seven findings, including advisory improvements. Require a credible item before keeping history and reject the synthetic email-shaped noise. Preserve drop and price provenance separately. Use the actual leader identity in chat, surface companion report errors and reject a malformed bare HTTPS prefix without a panic. Cache table order and use shared price expiry constants. Highest risk was unrelated history reaching storage.

### Spec

Seven findings. Preserve stacks in immediate summaries and keep them out of saved reports. Reprice the in-memory batch with its original identities and notes. Respect the recorded direction for cost reports. Keep desktop search queues separate from all available links. Grade jewels with their own limits. Carry the original owner and ID across replay and clear cached views when changing owner. Highest risk was substituting a same-text character drop for the explicitly selected league copy. Added regression tests.

### Validation

The age rules have two distinct effects. A direct, consistent sample loses medium confidence after 15 minutes. A protected item can still be flagged as an older ballpark leader for less than 24 hours, with a recheck warning. A base-only sample never values rare rolls. View prices in original units and compare full-precision equivalents when available.

The Rust formatting gate, all-target check, Clippy with warnings denied and offline workspace tests passed. 24 passed, 0 failed, 1 opt-in engine endurance case previously passed in M1. Three optimized desktop checks passed with image output enabled. Reviewed startup, Quick Loot at 1280 × 828 and 900 × 660, Loot History and the ask editor. Fixed clipped age and missing glyphs, centered the editor and confirmed keyboard text filtering and late-reply rejection.

Nine release CLI smoke scenarios passed on a minimal System32 PATH with a fresh home and no pack. The offline benchmark (same machine and fixture as M0, 25 trials per mode) measures through the complete Markdown table, process creation and capture included for cold runs. Seed restoration is excluded. It ran under restricted networking, with no price transport on this path. Rust cold median 98.867 ms, p95 100.410 ms. Warm median 8.535 ms, p95 9.413 ms. A separate 11-run smoke probe took about 93 ms for the version command alone. Release host SHA-256 `105da5c7b88f90ab3e56243d7726cdb14740b2fede6bede60819a9d08ba672ee`. Next gate is native consent, complete sync, Undo and real gear calculations.

## 2026-12-25 · M3 · Characters and upgrades

Based on M2 `253c2276271facc2e6657663ae785a61fe18d572`. Added account, snapshots, gear, desktop dialogs, build commands, schema 2, the private Lua adapter checks and the complete synthetic Ranger fixture. No shared or generated PoB source changes. The pinned calculator remains the fork's dev commit `c14083d742bdd069946ae201381389bbcf9848dd`. The updated bridge pack has SHA-256 `c529c9b70eb2c209e0b273cd77a4a0485db8c283dc2d807c04cf511174bd7a72`.

The fork's public registration is used for this interface on the owner's instruction. Reviewed guidelines, public-client flow and API resources again on December 25. See [account notes](GGG.md) for links and boundaries. Credentials last only for this process. A verified subject and character hash, league, selection and saved revision guard the final commit. Runtime requests reuse a warm worker and never pass bearer credentials to it. Only a signed synthetic import and fake account responses were tested. No live sign-in, game or real account data. The optional credential vault is unnecessary without persistent sign-in.

### Standards

Seven correctness issues and three advisory findings. The most serious was missing quest data silently erasing allocations. Require the collection and verify supported progress. Use an in-memory schema upgrade for read-only access to older homes. Save passive labels inside the snapshot transaction. Restore skill groups by stable selection. Prepare detailed previews off the UI thread. Report calculator failures separately from unavailable-engine fallback and exclude unparseable gear. Consolidate the desktop and CLI comparison service. Keep the cached flag for command compatibility since every simulation already uses the saved snapshot. Independent Rust slot validation cross-checks the upstream Lua result.

### Spec

Nine issues, including the two separate incomplete-import cases. The highest risk was a missing skill level silently becoming level 20. Require levels on ordinary actives, corroborate grants and default attacks in Lua, and distinguish missing quest data from explicit empty arrays. Other changes cover schema compatibility, same-name skill groups, tree jewel sockets, refreshed cross-league pickers, rate limits relative to response receipt, price provenance, complete Markdown details and local sync arguments. Recent drops can include the chosen character and shared league drops. A new comparison after sync uses the original saved IDs, even if a newer drop has arrived.

### Validation

The expanded gate caught an invalid synthetic allocation. The initial fixture used two ascendancy starts as weapon-set choices. Those could persist across otherwise empty imports. The corrected fixture follows ordinary Ranger paths, uses weapon nodes 56651 and 49691, two Intelligence choices, a Ruby at node 60735, a swap weapon, level 3 Spark with Rapid Casting I, Fireball, two broken boss faces and the level 7 Maligaro arm grant. The bridge now rejects ascendancy starts in weapon allocations. It flags the unsupported additional Impale effect. Saving a minimal plan can add default armor and zero quality, so the inactive-set comparison checks supplied values separately from defaults.

The signed engine checked full import and reload, a same-level +30 life change, repeated content, level-only roster metadata, invalid and stale replies, explicit empty collections, undo, an inactive item and skill plan, manual configuration and the original XML. Measured +10 Strength on the jewel replacement. Two ring positions each gained 22 life. The boots control separated an equipped +7 rune, +20 life and +20 movement percentage points without sockets, and +18 life from the proposed rune. Lost unique effects, required level and Strength, ambiguous skills and changed weapon sets are tested. The resistance test needs 11 cold after losing 23 from 87 at a 75 cap. Repacked 0.27.0 and 0.28.0 both passed the separate 71/101/71 control and Spark import.

Format, all-target check, Clippy with warnings denied and the workspace suite passed. 42 tests passed, zero failed, the M1 endurance test is separately opt-in. The signed calculator harness passed in both development and release modes. Three optimized desktop preview checks passed with image output. Reviewed Upgrade Check at 900 × 660 and 1280 × 828, the consent surface, expired roster, denial and the complete synthetic preview. Removed a stale Stats only message after a later measured comparison and made the save action reachable on short screens.

Eleven release command checks passed with a fresh isolated database and System32-only PATH. Single cold invocations on the M0 test machine took 2146 ms for preview, 2104 ms for full fixture save, 1792 ms for Fireball, 2059 ms for the two-ring check and 92 ms for Stats only. These are smoke timings, not percentiles. The database scan found no token markers. Host SHA-256 `2eb0ad840d75d5ce1e4016a19ad124f73c2be682a4d77403123d362e22dccf35`. The added OAuth, HTTP and zeroization crates list MIT or Apache 2.0 alternatives and the Windows Schannel binding uses MIT. Next gate is the market catalog, exchange, refresh policy and Instant Buyout verification.

## 2026-12-25 · M4 · Market

Based on M3 `e395db02e9ddd61a48bea7a91a71934a3aebe274`. Added the separate catalog index, schema 3 for public observations, the market, CLI, desktop and trade link modules, fixtures and tests. The account transport and engine are unchanged. See [market setup](MARKET.md) for providers and the offline workflow.

Reviewed the public GGG, RePoE, poe.ninja and Scout source boundaries. The native app gets public GGG hourly digests separately from its account connection. The eight unique and fifteen exchange overview feeds use an operator cache in accordance with provider guidance. No public backend has been provisioned. Without one, live category coverage stays partial. Saved snapshots work offline. Development tests used synthetic data for every price and network response except the explicit static game catalog download. No live listings or character data were accessed.

The local index used RePoE 1.0.1.2.2. It had 5,957 bases, 2,007 craftable entries, 518 unique records, 18,770 modifiers, 87,540 pool entries, 319 augments, 10,026 skills and 11,410 stat records. Level 73 Greatsword returned 140 eligible affixes. A single offline index took 1.609 s. The separate end-to-end catalog download and index took 11.972 s on the M0 machine. The 52,936,704-byte index is local and replaceable. No downloaded records enter Git.

A conflicting-rate test exposed a 295 Ex overview overriding a 303 Ex currency estimate. The exchange screen and lookup now share precedence and preserve the original units. The first cold timings for a complete base list and unique list were 700 and 248 ms. Hashing the generated query directly and holding a single read snapshot brought the separate smoke invocations down to 295.1 and 141.0 ms. No network or pack startup. This was a single cold run per command. The 19-command release smoke test covered 4,535 links with synthetic observations. The independent index audit checked all 4,524 catalog links. Verified dropped preferences, future required levels, edited links, unavailable sources, no matches and historical rechecks separately.

## Standards

The M4 review raised ten requirements and five design concerns. The highest risk was a character save that changed leagues without invalidating the cached Quick Loot report. Both entry points now clear the saved batch, stamp and selection before inspecting the new league. The other requirements covered unique review keys and history, offer constraints, missing variants and materials, conditional validation, refresh lookup failures, output consistency, catalog recovery, a deterministic UI clock and recording this gate.

The design review identified duplicate currency aliases, quote validation, JSON parsing and table selection, status inference from text, and a misleading refresh flag. Shared code now handles these operations. The active value and status flow directly from the typed row. Source names remain strings for interoperability with dated snapshots. Independent numeric priority, observation times and evidence checks determine ranking.

## Spec

The M4 review found three missing or partial paths and six incorrect behaviors. The most serious was losing player-reviewed observations when categories changed. The new review index preserves the original item and query identity. A matching market review can provide low-confidence guidance for a drop, with no automatic standout. The catalog protects high drop-level normal bases. Terms can match across columns. A dated exchange subset merges by currency. Sort values use the best sampled convertible band. An unconverted stack retains its original price. Offer validation checks quality, sockets, variant and known levels. Stale or missing feeds count as partial. Mixed batches survive navigation without replacing their timestamps. No additional scope was requested in the review.

M4 review totals are 15 standards findings, with cross-league cached results the highest risk, and 9 spec findings, with disappearing price evidence the highest risk.

### Validation

Format, all-target check, Clippy with warnings denied and the workspace suite passed. 60 tests passed, zero failed, the M1 endurance test remains separately opt-in. The signed character and gear harness also passed. Five optimized market integration checks and four optimized offscreen checks passed. Reviewed all four market pages at 900 × 660 and wider sizes, plus the quote, partial, stale and failure views. Adjusted column widths for the Buyout header and quote controls. The pending refresh test retains the filter, keyboard focus and league after a background reload. The mixed batch test keeps the original observation time and removes cached rows on a cross-league character save.

Rebuilt release SHA-256 `321ce93a67340db05b2c2cbd81d3f9161d6d9b2b62065f900275422d7e78897a`. All 19 cold command checks and both link audits passed again. Last cold samples were 267.5 ms for 2,007 bases and 126.8 ms for 519 unique rows. No live market price or login request was made. Next gate is the remaining command suite, real optimization and transactional migration on synthetic copies.

## 2026-12-25 · M5 · Planning, inventory and migration

The native [planning tools](PLANNING.md) and [migration](MIGRATION.md) share the same executable and versioned home as the seven desktop pages. New schema revisions isolate pending observations, character overlays, receipts, plans and import receipts. Costs use checked decimal amounts. Stash accept and explicit corrections are the only wallet writers. Buying or planning does not silently deduct a balance. Compared slots remain socket-free until a separate final layout is requested. Every measured trial uses disposable XML and an identified baseline.

The signed bridge now supplies allocated passive labels during import and optional skill, support and reachable passive metadata for progression. The desktop import and control tests still exercise PoB2's native importer. The upstream Lua source, generated modules and assets are unchanged. Rebuilt 0.27.0, 0.28.0 and dev with the same bridge. The development pack SHA-256 is `a8817d8e083cad3e934706b289cf39fbe917fdaf4e3d3176715a5dcebe4c1084`. Recorded the later handoff revision and its [post-release crafting proposal](CRAFTING.md) without expanding desktop navigation.

### Pre-review checks

- A release signed-worker run attempted all 17 glove offers in 2,298.5 ms. The 999 Intelligence item was excluded. The winner moved from −1.5 estimated points to 8.5 measured with +85 life. The 14 isolated probes took 2,112.4 ms. A protected-rune search checked 33 affordable alternatives in 5,939.6 ms and reached 74/74/75. Separate checks cover 12 Ex under a 40 Ex ceiling and a 5 Ex alternative saving 7 Ex for 22 fewer life.
- Tests verify the same occupied groups across standalone item, character loot, Quick Loot, stash and crafting. The two measured crafting endpoint pairs took 1,300.2 ms and gave +10/20 lightning and +80/99 life. Ambiguous copies, invalid promotions and a fully occupied rare stop or hold the attempt.
- The level 65–75 scenario measured 27 builds in 3,322.7 ms. Owned Rapid Attacks I and Trial Guard precede the 2 Ex gem. Two connected nodes become available at level 67, followed by 3 Ex boots at 70. Measured +91 life and +25% movement beyond leveling, 3 Ex reserved and a transient 0.516 mana/s gap. The source database was byte-identical. An independent System32-only CLI run reproduced five actions in 5,339.2 ms. Treating the gloves as a new purchase instead left the boots outside budget.
- A search for a late low-scoring winner behind unmet requirements evaluated 1,155 alternatives in 42.2 ms in release mode. All eight qualifying combinations counted. The ten-tuple run reported 1,145 unexamined. This test protects against a preliminary score removing viable estimates. More than 1,024 details are summarized separately from actual coverage.
- Windows OCR recognized a supplied synthetic image with 45 Ex and 2 Divine. Nothing entered the wallet before acceptance. The Windows console integration runs separate processes with only System32 on PATH. It covers explicit imports and corrections, previews, aliases, scoped loot, gear, earned levels, trade plans, stale offers, withdrawals, paid amounts, reconciliation and read-only reports.
- Imported a synthetic database made by the original Python CLI in an isolated copy. The native preview found two leagues, two characters, three drops, four history records, one reported spend, one plan, one purchase, one pending batch, one valid Undo and four companions. Verified the source and normalized recovery hashes, repeat application, separate 8 and 4 Ex balances, 2 Ex ask versus 1 Ex paid, and restoration from level 65 to 1. No credential sentinel appeared in the normalized backup or output database. Six native migration tests cover live WAL and uncommitted changes, SHM metadata, interrupted insertion and catalog recovery, stale previews, schema errors, ID conflicts, ownership, edited Undo and corruption. The importer never contacts a network provider.

## Standards

The M5 review against `a91c308b92f771683d7b022e0c1fb6e01442c3f4` raised thirteen documented concerns and five design concerns. The highest risk was a credential marker surviving in loot history and the converted backup. The corrections and disposition follow the original finding order.

1. Clean optional metadata before forming native records. Inspect normalized fields, reject remaining private markers, remove account settings and test the output and backup with synthetic sentinels. An initial broad match changed five Plague Bearer translations. Regression cases distinguish those descriptions from credentials.
2. Honor the gear service's comparable damage flag in both incremental and full fits, including invalid skill selections.
3. Lock special jewel sockets and ambiguous bases, including Montante. Identify new Bejewelled implicits from the catalog.
4. Save level and slot confirmations separately during sync. Undo restores them unless the player made newer edits.
5. Check receipt ownership for both live and archived equipment before import, then check it again on restoration.
6. Recalculate the immutable original outside the cache after a comparison batch. Discard drifted results. Independently verify the final progression build.
7. Share the original wallet selection between paid and material budgets. The suggested expansion to additional currencies would contradict the original stash test in `test_rate_cache.py`. Only currencies chosen by the saved budget are spendable when replacing rates.
8. Stop measured progression on level conflicts and show both levels.
9. Support scoped replay through saved IDs or a recent count. Reject replay with recording, incremental or private checks.
10. Treat a damaged digit alongside a readable counter as unknown.
11. Return engine hash, source, bridge and build provenance with measured fits.
12. Pass typed analysis targets and finalist identities into filter and recheck decisions. Track ownership independently of a translated reason.
13. Preserve a safe diagnostic if the optional catalog fails.
14. Require explicit replacement when importing a plan over an existing label.
15. Share the socket-adjusted estimate between preliminary and final scoring.
16. Use a single weapon-set suffix rule.
17. Use typed receipt states with compatible JSON labels.
18. Centralize worker provenance construction.

## Spec

The independent M5 spec review found six incorrect behaviors and three missing or partial paths. No extra product scope was identified.

1. The most serious error allowed a glove swap to invalidate unchanged boots. Check active equipment and Spirit against the precise socket-free measurement. Check the planned equipment separately. A measured test loses 25 Intelligence, then regains it only with the planned rune.
2. Withhold an unintended fallback skill's damage from character loot and both craft comparisons.
3. Report level-only conflicts and suppress spending.
4. Use one league-specific offline Scout snapshot, preserve the saved timestamp and reject incompatible custom rates.
5. Recheck earlier IDs inside the recording transaction. Even the second changed copy in newest-first history is protected from disposal.
6. Use Unicode case folding for tab filters, identity, duplicates and total balances.
7. Use common positive-gain qualification and ranking rules for crafting alternatives. Show coverage, error detail, shortfalls, best overall, best value, cheapest and the selected current price in the attempt unit.
8. Support read-only character-scoped ID and recent replay.
9. Infer old level overlays stored only in `build.level` and preserve their report times through Undo.

M5 review totals are 18 standards findings, with credential retention the highest risk, and 9 spec findings, with an unusable gear recommendation the highest risk.

### Validation

- From the root with the documented MinGW-w64 toolchain, development trust and the signed dev pack, set POB2_TEST_PACK and POB2_TEST_CATALOG_HOME and run the [checks](BUILD.md#engine-builds-and-tests) with --locked --offline. The release workspace suite with --release -- --nocapture passed 110 tests with no failures. The separate calculator harness passed the import, comparison, probes, exhaustive search, sockets, crafting and progression assertions. The one opt-in 150-calculation test passed separately in 27.52 seconds. Release host SHA-256 `b6f6e4871a13c63fd3673c39a374ba6df4685fb9939bbf4005d842cd7b5af7c4`.
- The repeated eight-drop release benchmark without a calculator or provider measured cold median 98.301 ms and p95 100.792 ms, warm median 8.539 ms and p95 9.732 ms across 25 trials each. The 1,155-combination estimate took 38.2 ms. Rechecked the planning walkthrough in isolated CLI processes, including budget, projections and a read-only database comparison.
- After review, ten focused migration tests passed. Rebuilt the source using the Python reference with synthetic records plus RePoE 1.0.1.2.2. The native preview, apply, second application and Undo passed in separate processes. Compared all 47,001 catalog records, 5,957 base-pool rows and 87,540 affix entries with no differences, including all five Plague Bearer descriptions. The level 73 Greatsword returned 140 eligible entries. The reference worktree and real databases were never used for migration.
- Debug checks also passed all 110 tests plus the signed harness, one opt-in ignored. Formatting, locked all-target check and Clippy with warnings denied passed. Compared all 64 legacy command paths and option names. 61 exposed equivalent switches under --home, apart from the three superseded build-sync desktop flags. The two desktop managers are superseded. The engine entry point currently takes HOME after its action. Integrate it with the combined update control in M6.
- Diff review included the new source files and fixtures and a scan for private paths and key material. No upstream or generated changes. All evidence is synthetic or public static data. Production provider access, live OAuth and real migrations remain outside this gate. Next is the signed desktop upgrade path, keyboard and layout review and an isolated Windows package.

## 2026-12-26 · M6 · Windows delivery

- Starting at `b7be2ad74bac68745baabd8844638c8e44a95198`, kept the fork at `c14083d742bdd069946ae201381389bbcf9848dd` for the bundled engine and upstream `cce19dded62c037ef570ebbcb7080dc18adb83cb` for comparison. No changes to the fork's original Lua, generated inputs or player data. All test profiles are synthetic. [Reproduction steps](DELIVERY.md) include key setup, an offline build, clean install and a disposable second release.
- Added the combined native and calculator update dialog, CLI, authenticated inventory, launcher, verification and recovery under `assistant/src/release`, `src/desktop`, `src/cli` and `src/engine`. Use a separate signing authority for Windows releases. Stage a complete immutable version and replace a small selection in one rename. Verify the selected EXE on forwarding and the complete installation on staging, verification and recovery. Each managed host retains its own calculator selection per home. Leave the original launcher intact. A changed input, failed validation or interrupted selection must preserve the previous pair.
- Closed a race between calculation, preview and save. Bind real jobs to the digest they opened and check the same digest under the update lock while saving. A second process can still change selections between operations. The stale preview then requires another review. The unsupported Squire collection now fails explicitly instead of dropping equipment.
- Updated the seven pages, compact navigation, keyboard controls, selectable values, modal scrolling, accessible names, full cell detail and recovery messages. Rendered 46 synthetic views including status errors, long labels, high DPI and 724 × 480 forms. A focus check caught the final recovery action below the visible window. The fix scrolls newly focused controls into view and the regression assertion checks their bounds.
- Added `New-Portable.ps1`, `New-Notices.ps1`, `Test-Portable.ps1`, the release signer, player instructions, notices and isolated Windows tests. The generated ZIP contains exactly six signed or inventoried files. Its checksum list stays outside the ZIP. Packages exclude player state, market data, development tools and private signing material. The local release source is intentionally offline. Live account authorization, live quote coverage and public release remain unverified.
- Rechecked the latest [future crafting examples](CRAFTING.md) in a disposable copy. The prototype reproduced the boots examples at 6 and 15 Ex, no guaranteed +110 result, and the level 73 versus level 82 Greatsword limit. With one open suffix, the illustrated standard Exalted Orb model has 81 eligible tiers and a 0.1676% unconditional T1 attack speed chance. This differs from the 1.8868% conditional tier probability. The proposal and HTML remain outside V1 navigation and distribution.

## Standards

The M6 reviewer assessed the initial diff and untracked delivery guide without running builds. File references below refer to that snapshot under `assistant/`. The validation record follows the two independent reviews.

### Documented requirements

1. **High** — `src/release/program.rs:213–229,372–390` and `release/mod.rs:139`. The call to `self.validate(ORIGINAL, home)?` assumes the original host’s independently selected pack works. A damaged pack prevents recovery while the new app is running despite `can_recover_program`. Engine recovery repairs the newer host only. Offer explicit recovery to the verified original bundle, retain valid independent selections and test the cross-host failure. See the error guidance in both AGENTS files and the recovery requirement in ENGINE.
2. **High** — `src/release/mod.rs:222–227,315–325` and `release/program.rs:314–325,335–361`. The receipt includes `&selection` but the install call drops that selection. Another process can change the original host’s engine during validation. An engine installation can also commit after an application switch. Lock and recheck both selections in a consistent order as required by the verified activation and pair preservation rules.
3. **Medium** — `src/desktop/panels.rs:646–675`. A missing cache displays Local and hides the first failure and its details. Use the same status calculation as `desktop/market.rs:308–355` to preserve useful errors per AGENTS. Possible duplicated code.
4. **Medium** — `tests/calculator.rs:62,77–81`. An assertion on `stale.is_err()` can pass because the baseline is missing or fail when the baseline has the same digest. Supply a distinct selection and check the specific error and unchanged storage. AGENTS asks for regression cases that fail for the original reason.
5. **Medium** — `src/desktop/preview.rs:668` and `release/source.rs:34–50`. Alt+U in a test can reach a configured release origin. Inject a deterministic local source as required by the scoped instructions and VERIFICATION.
6. **Medium** — `docs/assistant/PROGRESS.md:179–186` and `DELIVERY.md:140`. Include machine, counts, checksums and timings in the M6 record before closing the gate per the scoped instructions and roadmap.
7. **Low** — `tests/common/window.rs:54–58,143,160`. A visible titled window does not measure paint completion. Report time to a visible window, or instrument painting.

### Judgment calls

8. **Medium** — `scripts/New-Portable.ps1:94–105`. Possible incomplete verification. Scanning the bytes of a compressed pack misses secrets or paths in decoded members. Check verified, decoded sources before signing. The reviewer observed no leak.
9. **Medium** — `src/cli/updates.rs:126–141`. Possible primitive obsession. Different signed adapters or contents can share version and commit. Support pinning the reviewed receipt for engine updates.
10. **Medium** — `src/release/source.rs:95–104`, `release/mod.rs:307–319` and `engine/update.rs:137`. Possible duplicated code. Reuse verified metadata for identical bytes within one install. Preserve independent worker verification.
11. **Low** — `src/release/program.rs:232–252` and `engine/worker.rs:113–132`. Possible duplicated code. Share the restricted child environment and creation flags.
12. **Low** — `src/desktop/grid.rs:18–26,455–465,569`. Possible shotgun surgery. Positional width arrays and time formatting by title couple layout to report order and wording. Keep compact formatting and timestamp metadata with column definitions.
13. **Low** — `tests/portable.rs:152–166,241–255`. Possible duplicated code. Extract the repeated character file, sync and Spark check. Keep the first-drop timing separate.

## Spec

The independent M6 behavior review found seven issues. One was corrected during review. It identified no additional runtime scope. The crafting proposal stays outside the seven release screens.

1. **High** — Native reinstall can select an undisclosed calculator. ENGINE requires “One **Check for updates** control reports the installed revision and proposed compatible update.” The proposal in `src/release/mod.rs:222–235` uses the bundle but `release/program.rs:215–228` retains a previous independent selection. Bind the target’s effective calculator to the proposal and receipt and recheck under lock.
2. **High** — The bundle can drift from the signed inventory. ENGINE requires “Hash extracted files and verify reused copies.” The code in `src/release/program.rs:408`, `engine/update.rs:92–95` and `release/mod.rs:50–54` accepts a different individually signed pack at `baseline.pack`. Match its release digest on opening, inspection and recovery in packaged builds. Keep Quick Loot independent.
3. **Medium** — Damaged original calculator settings can block program recovery. ENGINE requires “Retain the previous working pair for recovery.” In `src/release/program.rs:213–228,372–390` restoring the original requires both its selector and pack to work. Enable explicit recovery to the original host with its verified bundle.
4. **Medium** — Unresolved sync conflicts are hard to inspect. GGG requires “Show the last successful snapshot, any unresolved conflicts and one Undo action.” The truncated status in `src/desktop/upgrade.rs:517–541` relies on hover. Offer keyboard-accessible details with the affected slots and level warnings.
5. **Medium** — Fresh previews can show incorrect content. VERIFICATION requires “Render all seven screens and account, sync, cache, error and recovery states offscreen with synthetic data.” In `src/desktop/preview.rs:230–233,258–266,685–715` missing inputs can show Quick Loot under Upgrade Check and consent in place of import. BUILD ran the renderer before the calculator. Require the inputs and assert page-specific content.
6. **Low** — Incompatibility errors lack actionable requirements. ENGINE says “Incompatible packs should identify the required host update.” Show the installed and required host major, bridge and runtime in `src/pack.rs:151–158`.
7. **Low** — Compact navigation omitted the refresh timestamp. FEATURES requires “Show the last successful local timestamp in the sidebar and highlight age over 24 hours.” Initially visible on hover alone in `src/desktop/panels.rs:668–678`. Updated during review in `desktop/market.rs:351–359,392–399` with visible text and an accessible name.

M6 review totals are 13 standards findings, with blocked recovery and cross-process activation races rated high, and 7 spec findings, with undisclosed or substituted calculators rated high.

### M6 corrections and regression evidence

- Bind the source and effective target calculator to the proposal. Recheck both under application and engine locks. Verify the bundled digest against the release inventory before a worker opens the pack. Repair an unusable original selection only on explicit recovery. Preserve a healthy independent calculator on reinstall or restore. Accept an exact reviewed receipt through `engine update --expected`.
- On the preceding ZIP, two new regression cases observed an accepted native install while the source engine was locked and an accepted, different signed pack at the bundle path. Both failures occurred for the intended reason. The calculator test now uses a distinct selection and verifies the error and original database. The update tests use local sources even when a network origin is configured.
- Reuse authenticated pack bytes in the installer while retaining independent checks in the worker. Use a common child process setup, a shared synthetic character helper, column-specific widths and time metadata, common market status, a keyboard-accessible snapshot dialog and specific host mismatch messages. Seed fresh previews from the signed calculator and assert their contents. Report window visibility as observed.
- Decode sources before signing the release inventory. A test path in a compressed copy of `bridge.lua` stopped the signer before it wrote a release. The archive harness rejected all seven invalid cases covering the ZIP checksum, traversal, duplicate name, link, case collision, extra entry and per-file checksum. The independent ZIP audit recomputed six file hashes and inspected 49,713,475 bytes across all 1,293 unique, decompressed pack entries. The separate public catalog passed its integrity check.

### M6 validation

The test PC runs Windows x64 on an AMD family 26 processor with 16 logical processors. Used PowerShell 7, Rust and Cargo 1.100.0 on x86_64-pc-windows-gnu, MinGW-w64 and embedded LuaJIT 2.1.1794386141. Tests used local development signing keys outside the checkouts. All profiles, drops, offers, responses and migrations were synthetic. Static data came from the pinned sources and RePoE 1.0.1.2.2.

- From the root, ran the [workspace checks](BUILD.md#engine-builds-and-tests) with `--locked --offline` where applicable, plus Clippy on all targets with warnings denied. Formatting, check and Clippy passed. Both debug and optimized tests passed 117 cases with zero failures each. The same six opt-in cases were scheduled separately. With `POB2_TEST_PACK` and `POB2_TEST_CATALOG_HOME` set, both additional calculator harness runs passed import, sync, Undo, gear, isolated probes, sockets, exhaustive search, crafting and progression. The separate harness uses its own main function and is excluded from the test count.
- Generated the [offscreen views](BUILD.md#render-and-review-the-desktop) in a new directory. All seven preview tests passed, including focus restoration and offscreen copy. Reviewed the seven pages, compact controls, clipped cell expansion, import, conflicting slots, failed refresh and update dialogs. Verified the dimensions of all 46 PNGs, including compact 724 × 480 and 200% rendering.
- Compared command help against all 64 legacy paths in isolated profiles. The packaged binary exposes 62. The joint updater replaces the two desktop managers. Native sync supersedes the old `build-sync` flags `--follow`, `--pob-desktop` and `--sync-received`. Ran 19 separate market CLI checks and decoded 4,535 Instant Buyout links. Both the exact item level and the default absence of a ceiling were checked. No listing fetches.
- A separate local signed directory trial rejected an altered calculator after review. Restored the reviewed file, installed it, confirmed the next check offered no change, rolled back and verified the original. Initially I ran this trial in the harness’s extraction directory while other tests were running. It added the expected `.versions/switch.lock`, so three later checks rejected the extra entry. Kept the strict six-file rule and reran the suite in an exclusive new extraction.
- Built twice with [New-Portable](DELIVERY.md#reproduce-the-local-build) and the pinned inputs. Both ZIPs and all six file hashes matched. The ZIP is 22,638,151 bytes. The cached pack build reused 1,293 files. Assembly and signing took 456.31 ms and 371.38 ms. The two readbacks took 6.16 and 5.98 ms to verify and 76.45 and 72.98 ms to decompress. These local runs exclude download time. Inspected 29 Windows system imports. The notices cover 310 dependencies with 213 distinct texts, plus the bundled notices.
- Ran [Test-Portable](DELIVERY.md#clean-install-and-upgrade-tests) with a 0.27.0 alternate and a private 0.1.1 candidate carrying 0.28.0 from the exported 0.1.0 assistant tree. The keyboard-driven synthetic account test passed. The two successful sync trials took 1,423.1 ms and 1,493.1 ms, including re-comparing the original ring in both positions. The second test import in each trial contained unsupported Squire gear and was refused, preserving the database. Undo and sign-out passed. The packaged worker ran the PoB2 importer and calculator.
- All four other portable tests passed in the fresh run, 0 failures and 0 skips in 141.97 seconds. The child processes had isolated temporary homes, copies of the six files outside the checkout and a System32-only PATH. Visible titled windows appeared within 959.7 and 214.6 ms on a private Windows desktop. Both closed cleanly. The first supplied offline drop took 96.25 ms. Disabling OAuth and removing the engine did not block read-only loot replay. This is a clean extraction and environment on the test PC, without a new OS installation.
- In this run the validated switch to 0.27.0 took 3,175.95 ms. Rollback including process invocation took 3,168.9 ms. The native upgrade took 4,298.12 ms and restoring 0.1.0 with its previous independent selection took 6,216.11 ms. Verified restart, changed source, invalid receipt, a substituted signed baseline, a locked selector, a damaged active program, a damaged original host selector, a missing original engine, interrupted commit, reinstall with an independent selection and unchanged database bytes. The disposable 0.1.1 program is excluded from delivery.

#### Checksums for the private 0.1.0 build

```text
b61f62cf2b8e301ef2a4a3c5f7de9460fea53327edf9f260b7c746502fc6bf97  LICENSE.md
fa7521d7c276eb9e28428a2dcd349c55c9be891ef553d352397c78653374e913  README.txt
d7cc437a1752de445be291724cc25e3185a0b3a036eb3070ed588d3b5e6afe9e  THIRD-PARTY.txt
a8817d8e083cad3e934706b289cf39fbe917fdaf4e3d3176715a5dcebe4c1084  baseline.pack
7f5cc7d38b880f1ea1f709e96e85f51d90fc983f7b93c9bbf7f9cd04932113c1  pob2-optimizer.exe
ba27262f2f2b34c81b919319e3a2e347474887dc51e9509c843407a6c8925143  release.p2
f22717df23b690441d65f965dad55724cdb11cf3fb5150d7716045df63201ea7  PoE2-Assistant-0.1.0-windows-x64.zip
```

#### End-to-end performance

The [eight-drop benchmark](BUILD.md#offline-quick-loot-and-history) reused the M0 fixture, restored the seed before each trial, omitted the calculator and used no network. Ran 25 trials per mode. Cold timings include executable launch and capture of the complete table. Warm timings use the release example's in-process CLI dispatch. The assertions require eight saved results, eight links and the 10.5 Ex standout. These timings do not measure screen painting.

| Offline recorded batch | Median cold | p95 cold | Median warm | p95 warm |
| --- | ---: | ---: | ---: | ---: |
| M0 reference | 229.397 ms | 238.994 ms | 25.622 ms | 32.533 ms |
| M6 packaged host and release CLI | 85.255 ms | 100.866 ms | 7.375 ms | 8.333 ms |

The separate `repeated_real_comparisons` case passed 50 baseline, swap and restore batches, 150 calculations, in 19.41 seconds. This brings the six opt-in cases to six passed with no remaining exclusions from the Rust test list.

Three consecutive [engine audit](BUILD.md#engine-builds-and-tests) trials used the same packaged host hash above, a System32-only PATH, the two M0 tag commits, and a deliberately broken, signed test adapter. Both releases and the bundled dev revision calculated 71, 101 and 71 life for Blade of Night and validated Spark. Both release digests are recorded below. On each switch the old worker completed ten batches during activation. Each trial rejected malformed, badly signed, altered and incompatible inputs, blocked an interrupted write and verified that restart and rollback preserved the XML. All measurements below are local medians in milliseconds. Each warm time is the median of the three per-run medians from seven batches of three calculations.

| Pack | Verify | Extract | Cold Lua initialization | First three | Validate and reload | Warm three |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 0.27.0 | 5.87 | 69.43 | 1382.97 | 303.93 | 1166.27 | 301.07 |
| 0.28.0 | 5.96 | 71.79 | 1406.72 | 313.10 | 1143.99 | 344.44 |

| Operation | Stage and inspect | Validate in fresh worker | Atomic selection |
| --- | ---: | ---: | ---: |
| Activate 0.28.0 | 169.89 | 3109.89 | 2.37 |
| Roll back to 0.27.0 | 81.10 | 2892.44 | 2.26 |

```text
f1ca0a8e4221c302660b0cc3c73f51031579f1a2bc17ba3c7313fb117bae6610  0.27.0.pack
ca0dbadd51c8a6d9f48f482e753120ba0e0775863c20a1029dcf7083d8dd27be  0.28.0.pack
```

#### Scope after validation

The seven local milestones are complete. No changes were made to upstream sources, generated data, the reference checkout, its private settings or any player profile. The Docker daemon remained unavailable for the upstream suite. The Windows worker checks exercised the pinned Lua inputs directly. Human screen-reader evaluation, live consent and character import, live market coverage, real migration, Authenticode, publication and deployment of an update feed were outside the local gate. Account linking uses the fork’s public-client metadata per the owner’s instruction. Before wider distribution, confirm registration coverage and review the production signing and provider setup in [GGG](GGG.md) and [Delivery](DELIVERY.md).

## 2026-12-26 · Character picker and Windows sign-in · 0.1.1

**Reproduction.** The 0.1.0 signed Windows build rejected a synthetic character when optional quest stats were removed. The same Ranger with an explicit empty list passed. A numbered ascendancy with that list failed the class check after PoB2 had imported it correctly. The account tests separately reproduced missing legacy item frames. No private payload was used to identify these causes.

**Implementation and review.** Preserve an omitted quest list in the digest and adapt only the disposable worker input. Warn on omission and stop if a prior boss placeholder would be erased. Verify exact internal ascendancy IDs in the active spec on import and reload. Recognize the four standard frame names, reject ambiguous replacements and report the schema field without response values. Let the signed weapon and grant check decide which top-level skills can omit a level. The same worker accepted Mace Strike with a club and refused Spark without a level. Required collections and identity checks remain in force.

A Windows generic credential stores only the refresh grant, subject hash and validated callback. The desktop renews it lazily on the next player request. Separate locks cover refresh and compare-before-write. A stale process cannot overwrite or forget a newer credential. A failed storage operation never falls back to a settings file. The temporary console sign-in remains independent. No access to existing PoB logins.

**Validation.** Formatting, locked offline checks, all-target Clippy with warnings denied, 119 regular tests and the signed calculator harness passed. Tested three exact internal IDs and two base classes, invalid inputs, preservation of existing quest rewards, same-level updates, selection changes, duplicate detection and Undo. The separate Windows vault test used an isolated synthetic target and removed it. A simulated desktop restart with automatic renewal reached preview in 2.97 s and sync in 1.64 s. A changed ring gave +30 life. Rejected Squire data left the database byte-identical. Two native windows appeared on a private desktop in 1.08 and 0.26 s. The first sandboxed upgrade test hit a temporary-path failure. The Windows test subsequently passed native upgrade, rollback, reinstallation and damage recovery without changing the saved database.

**Delivery.** Private x64 ZIP SHA-256 `49fc6011ca1ed18b66de9fea907caa0fbe0f983cead0e522c6ad80f71f5ee6c7`. The app and ZIP are together under `assistant/dist/0.1.1`. The signed baseline is byte-identical to 0.1.0. The earlier executable is unchanged. The earlier process did not save its grant, so the first real sign-in needs the player's browser consent. The Windows automation connection expired while attempting to launch the live trial. Real-account preview remains distinct from the verified synthetic cases.

## 2026-12-26 · Character verification · 0.1.2

The reported fourth equipment entry reproduced with an unnumbered Desert Rune. Preserve ordered inserts and check each reloaded Rune line. Infer occupied slots only. Keep explicit positions, jewel identities and capacities unambiguous. Check generated skill levels against the weapon set, the exact equipped slot and item, or the allocated granting passive. Keep normal gems, quality and supports strict. Follow the main skill's set for a first import. A read-only details view replaces a misleading complete snapshot if the calculator drops passives.

The signed bridge now accepts own-class weapon-only ascendancy nodes in a specialisation. All 1,292 other pack inputs were reused. The new pack digest is `891689909975659bd93cfeb2020ede9b0e304d8bdf8ee2342e9e069f67db2892`. A standalone LuaJIT rebuild hit a Windows launch error. The normal portable flags and offline release cache produced the verified pack.

**Separate user-authorized trial.** Launches of the signed application renewed the saved Windows sign-in. Across the trials four live roster positions passed preview, independent calculation verification and reload. The older tree lost passive allocations and produced the read-only result. A sync against another account no longer evicts a different valid session. No live build was committed or changed. The automated gates still use synthetic profiles only.

**Gates.** Formatting, locked offline checks, all-target Clippy with warnings denied, 120 routine tests and the signed calculator harness passed. Further checks exercised a simulated sign-in, restart, save, one-action sync, rejected changes, sign-out, clean offline install, engine switch and recovery. Windows opened on a private desktop in 1.05 and 0.23 s. The first offline item took 95.59 ms. Application update from 0.1.0 took 4.58 s and rollback took 6.64 s including validation. Damaged selection, fallback and reinstallation left the synthetic database unchanged.

The private ZIP lives alongside the extracted application under `assistant/dist/0.1.2`. SHA-256 `b8503949d039bc949711911ee020785fa538f9dd6bc1600a884a4ffee1b49901`. The two earlier builds remain intact.

## Crafting editor · 26 December

The eighth native page and `plan-craft` work from a checked item copy with a selected league. The earlier craft command and price browser stay available. The read-only reference, interactive prototype and three supplied fixtures underpin the tests. The generated index converts SQLite tier order before level filtering and records source digests. UI work stays on the cancellable worker. Leaving the page or changing an item invalidates its report.

Verified all four entry points, no mutation of the stored drop, late replies, keyboard navigation, scaled pages and six synthetic offscreen states. The catalog-free case checks the empty price table and exercises a supplied base row. A separate run uses the installed index. Byte comparisons matched the supplied fixtures. Standalone debug CLI calls including process launch took 2,020 ms then 381–392 ms on this host. This measures neither a warm in-app edit nor release performance.

Editor gate passed format, locked offline checks, all-target Clippy with warnings denied, 127 Rust tests, the signed calculator harness and eight focused checks with a real game catalog. Seven opt-in tests were skipped by the standard suite.

## Crafting guarantees and supplies · 26 December

The bounded solver and separate replay pass check all covered outcomes. Verified 80 Life and 34% total Fire at the supplied illustrative 6 ex, 90 Life at 15 ex, and a +100 counterexample to +110. Warm debug solves including replay took 9.0 and 7.8 ms across 24 states. Other checks covered a ring, reserved stock, cap zero, price direction and expiry, patch mismatches and observable roll branches. A five-roll fire example splits into three insert continuations and two finished results. Altered preconditions, removed or invisible branches and altered effects failed verification.

The generation tool joined 82 Essence IDs and names to PoB2, with two other records listed only. The standard promotion text applies to 57 before class and group checks. The index includes 319 augment definitions. The affected gate passed formatting, locked check, warnings-denied Clippy, 59 library tests, three console tests and 12 focused checks including offscreen rendering. No game actions, account or clipboard reads.

## Crafting progress and recovery · 26 December

The opt-in route uses native eligibility and an in-memory, league-specific journal. A paid input requires confirmation. New results must match the predicted successor. Costs at observation remain separate from the quote for the next step. Recorded recovery never guesses an unsafe removal. Full steps and scope are in [Crafting](CRAFTING.md#tracking-a-craft).

The scripted six-T1 path passed from failed opening and one new base through Magic retry, Regal miss, unique-lowest removal, tie, Lock preview, confirmed Annulment, both prefix additions, observed random fracture, suffix, one Echoes, a uniquely marked miss, Light and the final reveal. All six tier IDs and the 25% implicit were checked. Separate paths covered a rejected preview, verified Divine value reroll, combined-removal opt-in, forced steps, preserved keeper, rollback, charge confirmation and a desktop record/undo cycle. No probability was inferred from scripted outcomes. Formatting, check, Clippy, 63 library and three console tests passed. Offscreen tests included the Progress view.

## One-use odds · 26 December

Added independent hypothetical item edits and a grade comparison to the native planner. The Greatsword uses 81, 46 and 34 eligible rows. T1 speed has weight 100 out of 59,675, 30,675 or 22,175. The primary percentages per use are 0.168%, 0.326% and 0.451%. Ordinary Exalt gives 8.881% for the family and 1.887% conditional on that family. Verified the supplied weights against both sources and checked completeness on 206 bases. A decimal-place error in the first test expectation was corrected by hand division. Non-weapon tests now explicitly target Life.

Twenty focused tests including the rendered grade columns, formatting, all-target check, warnings-denied Clippy, 66 library and three console tests passed. Grades, hypothetical affixes, blocked groups, full sides, insufficient levels, exception-only families, unrelated unknown weights and an eligible suffix on the Augmentation step were exercised.

## Crafting costs and simulation · 26 December

Added the Rehearse view, historical and manual price scenarios, separate starting item value, replacement costs, reserves, gold fees, shopping caps and spending distributions. Added side Omen and Essence tier comparisons and reasons to exclude unverified methods. An independent implementation of the supplied table and seed matched both Rust models across all six runs for the fresh sword, one-Exalt case and a 1,000 ex cap. The 250-action primary simulation stopped 7,064 times at unsafe removal, 1,709 times at combined removal and 1,227 times at the limit. No sampled finish or finish cost was asserted. One ordinary Exalt hit 13 times in 10,000 against an expected 16.76 hits in this model.

The 24 targeted checks included a tower shield, complete cost of combined actions, limits, missing quotes, protected inventory, cancellation and keeping tests separate from recorded expenses. Reviewed twelve offscreen Crafting states and fixed compact wrapping. Normalized item JSON discards unrelated fields and Markdown treats unresolved text as data. No player data or live prices used.

The full offline gate passed formatting, all-target check, warnings-denied Clippy, 143 tests and the separate signed PoB2 harness. Seven environment-specific cases were left out of the default run. Existing single-action Essence and Exalted comparisons continued to produce the verified endpoints.

## Optional finished item checks · 26 December

The signed calculator gate exercised a verified boots branch, both six-T1 Greatsword endpoints, and an under-level build. Against the synthetic equipped boots the swap added 66–85 Life. The rune added 14 fire resistance, with 24 total change against the current item. The optional endpoint group took 2.92 seconds in the development harness. The rest of the signed calculator suite passed. The new view reuses the upgrade worker on disposable XML and requires a separate local selection. No GGG requests were made. The desktop report previews and no-ceiling Instant Buyout query were checked in the focused 24-test run.

## Crafting coverage, recovery and release review · 26 December

The final rules revision for this build is `1.0.1.2.2/7`. The catalog contains 1,771 named bases across 30 classes. The reviewed tier tables match 1,663 bases. Restrictions for unverified intrinsic effects, extra pools and unused entries leave 1,622 bases across 26 classes for community weight estimates. See [source checks and exceptions](CRAFTING.md#patch-review-and-reproducing-the-tables). The 47 profiles rebuilt byte for byte from the pinned 27 inputs. A changed boots input stopped generation. Truncating the binary profile disabled its estimates. A catalog source mismatch stopped planning.

A single-step rarity proof now enumerates every possible tier when the stat requirements already hold. For level 82 Rough Greaves all 129 ordinary Transmutation outcomes passed. Removing one outcome invalidated the proof. A reserved prefix prevented the guarantee. The locked Magic pair survived every applicable Regal result. No random tier is promised. Additional tests checked special prefix and suffix limits, fixed sockets, early Regal when Augmentation cannot help and stopping on incomplete input.

The tracker requires one explicit choice for each unwanted starting line. A full Greatsword with five keepers and 23% T2 speed passed a confirmed unique-lowest replacement. A second script replaced two separately selected off-target lines, resolving earlier tier-only values with a full paste. The other four lines survived. A free suffix with a missing prefix no longer offers a Jawbone. The offer reroll and Light instructions follow the current reveal state. The target counter, Plan, report and progress include reserved slots and final rarity.

The extracted program read the three supplied files directly. The originals and fixture copies matched byte for byte. The original sword retained its range implicit with five incompatible tiers. The new base admitted six. All three grade probabilities agreed with hand division. The two boots proofs and the 110 Life counterexample passed. The isolated data home remained empty.

A separate offline enumeration checked the packaged CLI on one representative per ordinary profile with a fixed sampling seed of 822625. The three synthetic Rare cases per profile had 3+2, 1+3 and 2+1 occupied lines, with no side selection, a prefix Omen and a suffix Omen respectively. The comparison independently filtered levels, shared groups, open sides and floor exceptions from the projected data. All 17,884 weighted rows across 141 inputs and 423 grade comparisons matched. Each blocked conditional rate stayed undefined. This verifies the arithmetic and denominator membership against the supplied tables. It cannot establish the game's hidden selection weights.

With the 25 December historical scenario and both models, the final packaged rehearsal ran 10,000 paths per model in 313 ms including process startup. No six-T1 path finished within the policy. Three primary and one alternate path reached five keepers. With the optional hypothetical replacement price of 17 ex and no shopping cap, primary consumption through stopping averaged 60,574.56 ex. Median was 49,521.21 and P90 was 127,300.36. The 1,000 ex cap reduced the mean to 793.15 ex. These are through-stop amounts. Completion cost remains unknown. No rehearsal wrote a receipt or used a real balance.

### Windows 0.1.3 checks

On Windows x64, Ryzen 7 9850X3D, formatting, all-target check and Clippy with warnings denied passed. The debug and optimized offline suites each passed 153 tests plus the signed calculator harness. The optimized crafting endpoint group took 2.53 s. Seven opt-in tests ran separately, covering Windows credential storage, the synthetic linked desktop, repeated calculator comparisons, the extracted app, private windows, engine recovery and program upgrades. The VM returned the same initial result on 50 independent before, after and restored comparisons. The offscreen checks generated 46 desktop and 16 Crafting views, including reduced width and high DPI.

The release planner benchmark measured a 61.44 ms initial parse including the offline catalog. Each warmed measurement used 51 calls to the Rust service with synthetic data. Times are milliseconds.

| Operation | Median | p95 |
| --- | ---: | ---: |
| Parse level 82 sword and check six tier predicates | 0.011 | 0.012 |
| Solve, replay and price Magic boots | 1.001 | 1.422 |
| New price book and independent replay | 0.054 | 0.088 |
| Full one-Exalt report | 4.308 | 5.227 |

The eight-drop offline Quick Loot benchmark ran without a calculator. Across 25 trials the cold median was 97.73 ms and p95 was 112.96 ms. Warm in-process median was 10.24 ms and p95 was 12.25 ms. Four further 25-trial cold batches alternated 0.1.2, 0.1.3, 0.1.3 and 0.1.2 in that order. Their medians were 97.34, 97.00, 96.86 and 97.43 ms. The warm service is compiled into the benchmark, so only cold starts compare the two executables.

The final private ZIP is `assistant/dist/0.1.3/PoE2-Assistant-0.1.3-windows-x64.zip` (24,059,464 bytes). The six extracted files are together in `PoE2 Assistant` alongside it. The program and pack have local signed inventories. No Authenticode signature, production key or public feed is provided. The Windows build checked 29 system imports. The isolated test desktop opened in 1.63 and 0.30 seconds. On the clean extracted copy the first offline item took 109.87 ms and the two-model rehearsal took 300.58 ms. The synthetic account flow exercised consent, restart, renewal, roster, preview, save, one-request sync, both ring slots, rejection, Undo and sign-out. No live login or account data was used in Crafting.

| Original | Upgrade to 0.1.3 incl. checks | Rollback incl. checks |
| --- | ---: | ---: |
| 0.1.0 | 6.49 s | 9.55 s |
| 0.1.1 | 5.58 s | 7.24 s |
| 0.1.2 | 6.32 s | 10.57 s |

Each pair restored the independent calculator selection and retained the synthetic database. The harness rejected a downgrade, handled damaged selectors and verified reinstallation. The signed engine reproduced 71 / 101 / 71 Life and Spark on the dev and 0.27.0 sources. Rechecked the installed copy's manifest, calculator and +90 Life result. Previous packages remain available.

| 0.1.3 artifact | SHA-256 |
| --- | --- |
| ZIP | `2dd8210d66a2602a8c6b2065fa6359566613e60bc15f334d80b4dfc32e779832` |
| Executable | `986626eb5ea5d0d8202c96aa0f7cafdc7aa77a4376a4f90931a1b3ab13bde2ba` |
| Signed application manifest | `c3a308f4bb6c2b199ecb637fb7d597613449a7a44dcf8d3cfdd8840e522d899d` |
| Calculator pack | `891689909975659bd93cfeb2020ede9b0e304d8bdf8ee2342e9e069f67db2892` |

### Upstream Lua checks on Windows

The Docker daemon was unavailable. The [local alternative](BUILD.md#baseline-checks) used the fork's pinned LuaJIT `2460b3ff93a1c955de3d62cfc825de7d68dc272e`, Busted 2.2.0-1 and luautf8 0.1.6-1. The input was a disposable Git archive of `.busted`, `src`, `spec` and `runtime/lua` at `c14083d742bdd069946ae201381389bbcf9848dd`. The interpreter, test modules and synthetic profile stayed outside the shipped app. No native changes were in that archive.

Under the original configuration the suite reported 1,345 successes, three failures and no errors or pending cases in 123.657 s. A second run with a callback observer reproduced the same three failures. All are `launch.promptMsg` assertions in `TestSkills_spec.lua` at cases starting on lines 539, 559 and 575. The skills file passes all 132 cases alone. In `TestItemsTab_spec.lua` the test at line 636 deletes the only item set. The following `newBuild()` refreshes an empty dropdown and the export callback in `Classes/ImportTab.lua` line 383 reads a nil value. A standalone reproduction confirmed that the error persists across another fresh build. Leaving out that one case, all 224 other item-tab and skill cases passed together.

An initial split run also exposed a separate Windows issue. The standalone graphics stubs return an empty script directory. A mocked OAuth failure in `TestPoEAPIAuth_spec.lua` calls `ResetDetails` then `UpdateMain`. The settings write went to `/Settings.xml` and failed with permission denied. The other files reported 1,252 passes and three failures in that run. Redirecting only the test settings directory to the disposable export allowed the five mocked auth cases to pass and the file to save locally.

With those settings and only the item-tab file separated, 1,252 other tests passed and the same three assertions detected a second stale prompt. The equivalent deletion in `TestSkillsTab_spec.lua` at line 162 leaves the skill-set dropdown empty. A separate minimal reproduction reached `ImportTab.lua` line 380 after deleting the last skill set and starting a new build. Both reproductions used only the headless helper, two initial fresh builds, a direct deletion, and two more fresh builds.

With a disposable settings directory and the same 76 files explicitly ordered by PowerShell `Sort-Object FullName` with the item tab last, all 1,348 cases passed in 136.719 s. That order exercises the three skill checks before either deletion. This result is order dependent. The original suite still has the failures recorded above.

The three-process check in [BUILD](BUILD.md#baseline-checks) passed 93 item-tab cases in 14.703 s, 46 skill-tab cases in 3.328 s and the remaining 1,209 cases in 139.000 s. There were no pending tests, errors or failures across those 1,348 cases. As a second partition, the 1,216 cases outside `TestSkills_spec.lua` passed in 138.469 s and its 132 cases passed alone in 20.656 s. No upstream assertions, helpers or generated data were changed.

The native UI has no operation to delete the final set. Rust handles sign-in. The pack omits the upstream OAuth implementation and denies file writes. Its [bridge](../../assistant/engine/bridge.lua) checks for pending prompts before returning a result. A failed request discards the Lua VM in [the worker](../../assistant/src/engine/worker.rs). The packaged recovery test compares a known control after a malformed build, an unsupported version and an invalid import. None changed the next result.
