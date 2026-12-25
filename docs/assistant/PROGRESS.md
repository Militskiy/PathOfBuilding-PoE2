# Implementation log

## 2026-12-25 · M0 · Baseline

- Fork `Militskiy/PathOfBuilding-PoE2` at `c14083d742bdd069946ae201381389bbcf9848dd`. Its parent is upstream dev `cce19dded62c037ef570ebbcb7080dc18adb83cb`, checked with ls-remote. Local branch `assistant/native-desktop` from origin/dev. A clean sparse checkout at the same fork tip permits development during the full history download.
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

Based on M1 `4b95f26af0ebad8e8f3269921ccae3b4279a0d22`. Implemented the egui shell, Windows history reader, direct Rust CLI, item parser, rules, trade filters, evidence, tables, history and versioned SQLite storage under assistant. Existing PoB2 code remains unchanged. Reused the reference's original artwork and the 36 item rule sets. Bundled the Exiled Exchange 2 attribution alongside the filter adapter. No external overlay or listing requests. Windows history is available only through the requested input mode. No live clipboard, sign-in or browser actions were tested.

### Standards

Seven findings, including advisory improvements. Require a credible item before keeping history and reject the synthetic email-shaped noise. Preserve drop and price provenance separately. Use the actual leader identity in chat, surface companion report errors and reject a malformed bare HTTPS prefix without a panic. Cache table order and use shared price expiry constants. Highest risk was unrelated history reaching storage.

### Spec

Seven findings. Preserve stacks in immediate summaries and keep them out of saved reports. Reprice the in-memory batch with its original identities and notes. Respect the recorded direction for cost reports. Keep desktop search queues separate from all available links. Grade jewels with their own limits. Carry the original owner and ID across replay and clear cached views when changing owner. Highest risk was substituting a same-text character drop for the explicitly selected league copy. Added regression tests.

### Validation

The age rules have two distinct effects. A direct, consistent sample loses medium confidence after 15 minutes. A protected item can still be flagged as an older ballpark leader for less than 24 hours, with a recheck warning. A base-only sample never values rare rolls. View prices in original units and compare full-precision equivalents when available.

The Rust formatting gate, all-target check, Clippy with warnings denied and offline workspace tests passed. 24 passed, 0 failed, 1 opt-in engine endurance case previously passed in M1. Three optimized desktop checks passed with image output enabled. Reviewed startup, Quick Loot at 1280 × 828 and 900 × 660, Loot History and the ask editor. Fixed clipped age and missing glyphs, centered the editor and confirmed keyboard text filtering and late-reply rejection.

Nine release CLI smoke scenarios passed on a minimal System32 PATH with a fresh home and no pack. The offline benchmark (same machine and fixture as M0, 25 trials per mode) measures through the complete Markdown table, process creation and capture included for cold runs. Seed restoration is excluded. It ran under restricted networking, with no price transport on this path. Rust cold median 98.867 ms, p95 100.410 ms. Warm median 8.535 ms, p95 9.413 ms. A separate 11-run smoke probe took about 93 ms for the version command alone. Release host SHA-256 `105da5c7b88f90ab3e56243d7726cdb14740b2fede6bede60819a9d08ba672ee`. Next gate is native consent, complete sync, Undo and real gear calculations.

## 2026-12-25 · M3 · Characters and upgrades

Based on M2 `829d3f4a399c00e35ce37659060988713bdfdc13`. Added account, snapshots, gear, desktop dialogs, build commands, schema 2, the private Lua adapter checks and the complete synthetic Ranger fixture. No shared or generated PoB source changes. The pinned calculator remains the fork's dev commit `c14083d742bdd069946ae201381389bbcf9848dd`. The updated bridge pack has SHA-256 `c529c9b70eb2c209e0b273cd77a4a0485db8c283dc2d807c04cf511174bd7a72`.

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

Based on M3 `e26c096e8d5d8ab764a950373b6fc7a07dd921c7`. Added the separate catalog index, schema 3 for public observations, the market, CLI, desktop and trade link modules, fixtures and tests. The account transport and engine are unchanged. See [market setup](MARKET.md) for providers and the offline workflow.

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

The M5 review against `ce10b17ebe4d3b04de4ebb299d0ad0bff42b38e8` raised thirteen documented concerns and five design concerns. The highest risk was a credential marker surviving in loot history and the converted backup. The corrections and disposition follow the original finding order.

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
