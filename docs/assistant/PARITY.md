# Capability and command inventory

The reference evidence column names the inspected working source or synthetic test. Each row assigns an implementation owner and a regression target. Status applies only to the native implementation. Details and timings are in [the log](PROGRESS.md).

| Capability | Reference evidence | Implementation | Test | Status | Remaining gap |
| --- | --- | --- | --- | --- | --- |
| doctor, init | cli, store | src/storage | fresh home and doctor | Verified M2 | — |
| desktop-info, seven pages | commands.rs, theme.rs, panels.rs, results.rs, preview.rs | src/desktop | offscreen, late result | Verified M4 | release states in M6 |
| engine | pob_engine, pob.lua, simulation, worker | src/engine, pack.rs | --engine-audit, repeated_real_comparisons | Verified M1 | distribution UI in M6 |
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
| account-session, character-sync | account, account_session, test_character_import | account and snapshots | synthetic PKCE and signed calculator | Verified synthetic M3 | live sign-in excluded |
| character-page, Desktop response listener, log watcher | roster, pob_handoff, pob_window | account | no background login | Superseded | preserve old data |
| builds, build-sync, sync | build_sync, store | snapshots | preview receipt and atomic Undo | Verified M3 | local XML and build codes, no external app discovery |
| market-open | trade_urls, trade.rs | src/trade | bounded share decoding and scope | Verified M2 | browser opening by player only |
| market-status, market-refresh | market_cache | cache | conditional retry | Verified synthetic M4 | live economy categories require an operator relay |
| market-bases | market_index | market | exact levels | Verified M4 | catalog download or local index |
| market-uniques, unique-prices | unique_prices, market_index | market | Headhunter | Verified M4 | observed prices only |
| market-exchange, market-quote | test_exchange | exchange | midpoint expiry | Verified M4 | no live bids assumed |
| rates, rates-refresh | rate_cache | exchange | historical digest | Verified synthetic M4 | no live rate requests |
| catalog, lookup, affixes | catalog, affixes, sources | catalog | item eligibility | Verified M4 | catalog data stays local |
| start, show, history | store | profiles | saved revision | Planned M5 | state |
| equip, level, rune | store, daily-updates | profiles | manual conflicts | Planned M5 | reconciliation |
| profile, analyze | analysis, build-analysis | analysis | isolated probes | Planned M5 | profile weights |
| stash import, list, review, accept, discard, remove | stash_cli, vision, stash | stash | pending entries | Planned M5 | image review |
| owned, currency | stash, purchases | economy | separate tabs | Planned M5 | known balances |
| purchase, purchases | purchases | economy | explicit spend | Planned M5 | receipts |
| loot | loot, loot_history | loot | character versions | Planned M5 | separate history |
| trade-plan, search, offer | assisted, market_queue, trade_links | plans | buyout queues | Planned M5 | recheck |
| rank, optimize, loadout | optimizer, runes, test_loadout | optimizer | 17 offers | Planned M5 | exhaustive cost |
| craft | crafting, recipes | crafting | full rare | Planned M5 | material costs |
| progress | progress, progress_sim, progress.lua | progression | 65 to 75 | Planned M5 | prerequisites |
| Migration | store, build_sync, desktop, providers | migration | WAL and replay | Planned M5 | opt-in backup |
| Windows distribution | Build-Desktop, package_desktop | release | clean extraction | Planned M6 | isolated PATH |

## Reference boundaries

- The reference PowerShell ql.ps1 uses quick-loot --chat --history --record. A supplied file replaces history and private replaces record. The short ql conversational shortcut uses --brief instead. The single-item command accepts one file and optional base, league and unique variant. Quick-compare aliases loot-compare without a character.
- Desktop packets carry markdown, ids, row_ids, count, ex_values, currencies, observations, searches, can_save, cache_requested and cache. Keep row order, null identities for transient entries, absolute prices, link keys, warnings and provenance together. Reference shortcuts use table, brief, chat, desktop JSON and raw JSON. Input modes include supplied file, saved batch or IDs and one requested filtered history read.
- The legacy SQLite file is assistant.sqlite3. Character keys are name plus league. Tables include characters, history, searches, build_restore, character_pages, stash_batches, stash_items, currency_log, loot_versions, loot_spend, purchases, catalog, base_pool, affixes, unique_prices, market_attempts, market_snapshots, economy_unique, exchange_cache, exchange_prices and exchange_quotes. Some are lazy. Preserve equipment XML, JSON overlays, ownership, filters, ordering and recorded evidence.
- Companion formats include desktop-skills.json, loot-rules.json, character-list.json, rates snapshots and league-scoped loot-prices observations including broader and exchange records. Do not copy application configuration, credentials or runtime settings.
- Synthetic inputs inspected include the two-set Blade of Night Ranger, Trial Band, Demo offers, weights and progression options. Normative UI references are the original synthetic Quick Loot, Upgrade Check, stale Market Cache, Headhunter and Currency Exchange previews.
- Retain the full upstream MIT and third-party notices, LuaJIT and Lua notices, and the Exiled Exchange 2 MIT attribution (Alexander Drozdov, source revision a025aebee21c7cda8076186806df482bba791204). Use only the supplied original desktop artwork. Load installed Windows fonts at runtime. Inventory locked dependencies again for the release.
