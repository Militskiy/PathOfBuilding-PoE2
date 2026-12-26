# Capability and command inventory

The reference evidence column names the inspected working source or synthetic test. Each row assigns an implementation owner and a regression target. Status applies only to the native implementation. Details and timings are in [the log](PROGRESS.md).

| Capability | Reference evidence | Implementation | Test | Status | Remaining gap |
| --- | --- | --- | --- | --- | --- |
| doctor, init | cli, store | src/storage | fresh home and doctor | Verified M2 | — |
| desktop-info, nine pages | commands.rs, theme.rs, panels.rs, results.rs, preview.rs | src/desktop | offscreen, AccessKit, Account on Alt+9, late result, private desktop | Verified M4, M6, [Account page](PROGRESS.md#account-page--26-december-2026) | manual screen reader review pending |
| engine | pob_engine, pob.lua, simulation, worker | src/engine, pack.rs | --engine-audit, repeated_real_comparisons | Verified M1, M6 | local development trust |
| updates, engine check, install, verify, rollback and recovery | launcher, release and rollback tools | src/release, src/desktop/updates | signed 0.1.4 and 0.1.5 test pair, calculator recovery and tamper rejection | Verified locally | [fresh extraction for the first rename](DELIVERY.md#first-upgrade-from-poe2-assistant), no production feed |
| pob-release, pob-desktop | pob_release, pob_desktop, handoff.rs | updates | bad candidate | Superseded | one host and pack |
| quick-loot | test_quick_loot | src/loot | quick, quick_bench | Verified M2, M4 | — |
| ql, ql.ps1 | cli, ql.ps1 | src/cli, scripts/ql.ps1 | supplied mode, report privacy | Verified M2 | — |
| item | cli, items | src/item | English PoB, game and variants | Verified M2, M4 | high-level bases use the installed catalog when available |
| loot-rules | loot_rules, substats | src/score | threshold changes | Verified M2 | — |
| loot-history, loot-compare | loot_history | src/loot/history | version isolation and ID replay | Verified M2 | — |
| quick-compare | cli | src/loot/history | directional cost reports | Verified M2 | — |
| loot-prices | loot_prices, valuation | src/price | spread, stale, overlap, standout, scopes | Verified M2, M4 | — |
| gear-check, simulate | simulation, test_loadout | gear | calculator, characters | Verified M3 | unsupported modifiers flagged |
| character-list, characters | roster, desktop | account and snapshots | cross-league and roster-only tests | Verified M3 | local summaries by default |
| plan-craft | Crafting specification and three JSON fixtures | src/craft/planner, src/desktop/crafting, src/cli/crafting | proof replay, recovery walkthrough, cached pricing, weighted pools, seeded rehearsal, signed swaps and offscreen desktop | C1–C7 | reviewed rules and community estimates only, see below |
| account-session, character-sync | account, account_session, test_character_import | account and snapshots | synthetic PKCE, Windows credential round trip, restart, numbered ascendancies, rune verification, weapon-only passives, swap attacks, read-only tree mismatch and signed calculator | Verified M3, M6, 0.1.1, 0.1.2, [opt-in launch sync](PROGRESS.md#sync-on-launch--26-december-2026) | separate opt-in live diagnostic, Squire data refused |
| character-page | roster | snapshots/bookmark | console, migration | Verified M5 | local validated shortcut only |
| Desktop response listener, log watcher, follow, sync-received | pob_handoff, pob_window, build_sync | account | no background login | Superseded | preserved local data |
| builds | saved_builds | cli/characters | console | Verified M5 | explicit folder or profile imports only |
| build-sync, sync | build_sync, store | snapshots | preview receipt, atomic Undo, console | Verified M3, M5 | local XML and build codes, no external app discovery |
| market-open | trade_urls, trade.rs | src/trade | bounded share decoding and scope | Verified M2 | browser opening by player only |
| market-status, market-refresh | market_cache | cache | conditional retry | Verified synthetic M4 | live economy categories require an operator relay |
| market-bases | market_index | market | exact levels | Verified M4 | catalog download or local index |
| market-uniques, unique-prices | unique_prices, market_index | market | Headhunter | Verified M4 | observed prices only |
| market-exchange, market-quote | test_exchange | exchange | midpoint expiry | Verified M4 | no live bids assumed |
| rates, rates-refresh | rate_cache | exchange | historical digest | Verified synthetic M4 | no live rate requests |
| catalog, lookup, affixes | catalog, affixes, sources | catalog | item eligibility | Verified M4 | catalog data stays local |
| start, show, history | store | profiles | profiles, console | Verified M5 | partial notes remain unmeasured |
| equip, level, rune | store, daily-updates | snapshots/edits, runes | profiles, console | Verified M5 | confirmation stays set-specific |
| profile, analyze | analysis, build-analysis | analysis, profiles | profiles, calculator | Verified M5 | measured probes require the pack |
| stash import, list, review, accept, discard, remove | stash_cli, vision, stash | stash | stash, console, synthetic Windows OCR | Verified M5 | unknown cells require review |
| owned, currency | stash, purchases | optimizer/inventory, stash | optimizer, console | Verified M5 | only accepted balances count |
| purchase, purchases | purchases | purchases, money | profiles, plans, console | Verified M5 | explicit payments only |
| loot | loot, loot_history | character_loot | optimizer, console | Verified M5 | character-specific history |
| trade-plan, search, offer | assisted, market_queue, trade_links | plans | plans, optimizer, console | Verified M5 | live stock requires recheck |
| rank, optimize, loadout | optimizer, runes, test_loadout | optimizer | optimizer, calculator | Verified M5 | measured or explicitly estimated |
| craft | crafting, recipes | craft | crafting, calculator | Verified M5 | limited to supported methods, unknown odds |
| progress | progress, progress_sim, progress.lua | progression, engine/bridge.lua | progression, calculator | Verified M5 | bounded disposable plan |
| migrate | store, build_sync, desktop, providers | migration | migration tests, original Python fixture | Verified synthetic M5 | real migration requires explicit request |
| Windows distribution | Build-Desktop, package_desktop | release | Test-Portable, Windows title and metadata, six files, clean extraction under a restricted PATH | Verified locally in 0.1.4 | no binary release or production signing |
| Existing Windows profiles | 0.1.3 builds, loot and preferences | storage, account/vault, migration | both launchers on synthetic default and custom homes, fake credential store | [Verified locally](PROGRESS.md#poe2-optimizer-014) | live account renewal excluded |

## Reference boundaries

- The reference PowerShell ql.ps1 uses quick-loot --chat --history --record. A supplied file replaces history and private replaces record. The short ql conversational shortcut uses --brief instead. The single-item command accepts one file and optional base, league and unique variant. Quick-compare aliases loot-compare without a character.
- Desktop packets carry markdown, ids, row_ids, count, ex_values, currencies, observations, searches, can_save, cache_requested and cache. Keep row order, null identities for transient entries, absolute prices, link keys, warnings and provenance together. Reference shortcuts use table, brief, chat, desktop JSON and raw JSON. Input modes include supplied file, saved batch or IDs and one requested filtered history read.
- The legacy SQLite file is assistant.sqlite3. Character keys are name plus league. Tables include characters, history, searches, build_restore, character_pages, stash_batches, stash_items, currency_log, loot_versions, loot_spend, purchases, catalog, base_pool, affixes, unique_prices, market_attempts, market_snapshots, economy_unique, exchange_cache, exchange_prices and exchange_quotes. Some are lazy. Preserve equipment XML, JSON overlays, ownership, filters, ordering and recorded evidence.
- Companion formats include desktop-skills.json, loot-rules.json, character-list.json, rates snapshots and league-scoped loot-prices observations including broader and exchange records. Do not copy application configuration, credentials or runtime settings.
- Synthetic inputs inspected include the two-set Blade of Night Ranger, Trial Band, Demo offers, weights and progression options. Normative UI references are the original synthetic Quick Loot, Upgrade Check, stale Market Cache, Headhunter and Currency Exchange previews.
- Retain the full upstream MIT and third-party notices, LuaJIT and Lua notices, and the Exiled Exchange 2 MIT attribution (Alexander Drozdov, source revision a025aebee21c7cda8076186806df482bba791204). Use only the supplied original desktop artwork. Load installed Windows fonts at runtime. Inventory locked dependencies again for the release.

## Additional native Crafting milestone

| Scope | Implementation | Verification |
| --- | --- | --- |
| Equipment and targets | Native Crafting, Alt+8, plan-craft JSON and Markdown, four Plan craft entry points, exact or minimum values, item totals, Keep, Improve, May replace, reserved slots and rarity | Supplied Greatswords, Magic boots, rare equipment, ring, grouped hybrid, level thresholds, invalid flags, late responses, catalog and catalog-free profiles |

Guaranteed planning uses a five-step bounded search, branch replay, visible roll conditions and the league exchange book. Pricing and reachability are separate. The boots and Iron Ring examples, one-step rarity upgrades with complete tier replay, patch invalidation, counterexamples and stock limits are covered. See [verified scope](CRAFTING.md#guaranteed-plans-and-materials).

Interactive recovery is opt-in. The native Progress view uses confirmed local inputs, stop conditions, observable outcomes and undo. Each removal of an unlocked starting affix requires a separate selection. The final-slot check tests both the open side and the missing tier. The CLI exposes the next operation with `plan-craft --risk`. Rehearsals have no journal entry point. Neither the signed engine nor the account database participates in these transitions.

One Exalt exposes primary, alternative and even-side-first estimates where available. The 47 profiles match 1,663 catalog bases. Base restrictions leave 1,622 usable for modeled weights across 26 classes. Patch checks cover each tier, level, effect, side, group and denominator. Hidden game weights remain uncertain. Other ordinary pools retain eligibility and price evidence. Reveal, preview and numeric value distributions remain unverified. See [model notes](CRAFTING.md#check-one-exalted-orb).

Crafting costs and rehearsal are local per league. The sampler uses the progress policy, a fixed seed and 10,000 paths per model. The six-slot comparison uses Exalted Orbs. Unknown reveal distributions and unsafe removals stop forecasts. The historical scenario and replacement price are explicit choices. Only a separate player observation can charge the ledger. See [rehearsal settings and checks](CRAFTING.md#rehearse-a-route).

Optional character impact uses the same calculator, slots, skill checks and socket-free swaps as Upgrade Check. Numeric endpoints, hypothetical targets and verified outcomes have distinct labels. An explicit-click base search and read-only reports are available in Crafting. See [comparison and export](CRAFTING.md#check-character-impact-on-a-copy).
