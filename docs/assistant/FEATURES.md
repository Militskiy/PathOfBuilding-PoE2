# First release of the redesigned PoB2 interface

The fork opens on Quick Loot. Expose the local assistant's nine pages and their controls in the Rust interface. Use Account for sign-in and character management. Preserve PoB2's tree editor, gem planner, items editor, full Calcs view, configuration and trading code for future interface work.

## Shared UI

Recreate the reference Windows UI in Rust. Keep its dark charcoal surfaces, gold selection and headings, teal success indicators, amber stale warnings, readable serif titles, league picker, left navigation and workspace tables. Use assets with appropriate redistribution rights. Check the actual reference at narrow and wide sizes. Preserve keyboard focus, readable scaling, text alternatives to color, copyable values and full text for clipped cells.

Render an interactive table by default, with Markdown and structured JSON available from the same data. Filter all loaded rows as the player types. Reset pagination on filter changes. Sort the complete result before paging. Sort numeric values before display rounding. Keep unknown conversions last in both directions. Preserve row selection by identity. Display source, freshness, original amount and currency, Exalted equivalent and warnings where relevant. Ignore late worker replies for old inputs.

## 1. Quick Loot

**Decision.** Sell, keep, hold for a price check, review, disenchant or vendor. Quick Loot depends only on the league. No selected character, PoB initialization, account, AI or network round trip on the first-result path.

- Startup shows saved drops only. A deliberate check reads recognized Windows clipboard-history items once. A supplied batch or file replaces that read. Never monitor, change or clear clipboard history. Filter non-game content before storage or logging. Preserve last N, replay, deduplication, read-only, offline, private and no-prices semantics.
- Return a compact sortable table immediately. Show the independent grade out of 100, practical action, short reason, approximate value, original median and spread, sample count, age and exact matching Instant Buyout link where available. A high crafting value can coexist with a zero score. Missing prices remain unknown.
- Identify the item class, rarity, item level, base, quality, sockets, corruption, variant and defining rolls. Preserve salvage hints, protected items, estimated affix openings and earlier versions. Keep a normal item-level 73 Greatsword with 25% increased melee strike range for price review even at 0/100. Use item level 73 as both bounds for the exact search.
- Use matching saved observations and league estimates first. Preserve the reference rule for a clear standout. Require a sellable direct sample with at least three consistent asks, a comparison item, a median at least twice the runner-up and a low above every comparable high. Use valid exchange rates or like currencies. Broad searches, estimates, stacks and conflicting winners cannot establish a leader. Show the full quick table and suppress remaining optional searches unless the player requests all.
- For unpriced rares, build Exiled Exchange 2 style searches locally using the supported filter adapter and retain its attribution. Group identical searches. Keep exact and relaxed samples separate. A base-only match never values rare rolls. Precompute permitted links without fetching listings. Omit network work in local modes and all price links in no-prices mode.

## 2. Upgrade Check

Choose a league and use the character selected in Account. Choose an active PoB skill and selected or recent drops. Allow **Compare** from Quick Loot and history. Use [native character sync](GGG.md) and the [embedded engine](ENGINE.md). Re-run an existing comparison on the same saved item IDs when returning from Account after a successful sync. Keep a **Stats only** fallback clearly labeled when simulation is unavailable.

Check both legal ring positions, empty slots, item requirements and special equipment. First show actual equipped totals. Then remove socket effects from both sides of each changed slot while keeping unaffected slots intact. Show final planned rune effects separately. Report skill and weapon set, DPS, life, energy shield, defenses, capped and uncapped resistances, overcap, movement, Spirit, sustain, lost effects and unmet requirements where available. An invalid skill or changed weapon set cannot support a comparable DPS claim. Prioritize movement on boots. Keep grade, value and simulated benefit independent.

## 3. Loot History

Preserve league-only and character-specific records, stable IDs, versions, batch replay, search, duplicate feedback, saved price evidence, explicit version comparison and selection for Upgrade Check. Never infer a sale, payment, equip action or craft cost from copying an item. Keep manual reports, purchased items, balances and confirmed spending distinct.

## 4. Unique Prices

Index supported uniques across categories. Preserve identity by name, base, corruption, variant and league. Show source age, available estimates and reviewed asks separately. Search **Headhunter** character by character, retain its full-list rank and original price, and compare via unrounded Exalted equivalents. Show missing coverage explicitly.

## 5. Crafting Bases

Index the supported catalog across equipment types for item levels 60–100, with drop eligibility, base or class search, exact level filters and matching buyout links. Distinguish a catalog entry from an observed price. Keep exact-level observations, broader samples, quality and sockets identifiable. Never fill gaps with zero or nearby listings presented as exact matches.

The proposed [Crafting planner](CRAFTING.md) follows this release. Crafting Bases remains a price browser.

## 6. Currency Exchange

List all supported currencies and materials, including those without quotes. Show the completed hour's volume-weighted average in Ex, direct and indirect conversion routes, source hour and any fallback estimate. A bid/ask midpoint requires both sides in the same orientation and comparable units. For quotes of 330 and 320 Ex per unit, the midpoint is 325. Historical high/low data cannot stand in for live buy/sell quotes. Preserve manual two-sided overrides, 24-hour expiry and reset. Apply conversions consistently to prices, samples and stacks without changing tracked balances.

## 7. Market Cache

Offer manual refresh and local coverage by category, provider, league, failure and time. After a successful refresh, the first eligible recorded check on a new local day may start one background refresh. Return the existing table first. Deduplicate concurrent attempts. Keep startup previews, private, read-only, offline and no-price runs free from implicit refreshes. Allow an explicit retry. No service or scheduled task.

Show the last successful local timestamp in the sidebar and highlight age over 24 hours. Preserve previous values and timestamps on failure. Mark partial coverage. Distinguish offer freshness from cache age. Retain the reference's separate reviewed sample rules at 15 minutes and 24 hours. Keep historical observations, provider estimates and confirmed purchases separate.

## 8. Crafting

Open **Crafting** from the workspace or use **Alt+8**. Bring in one Normal, Magic or Rare item as JSON, choose an example or select **Plan craft** in Quick Loot, Loot History, Upgrade Check or Crafting Bases. Show recognized groups, tiers and uncertainties before any recommendation. Review deterministic plans first, allow explicit opt-in for conditional actions, compare one Exalted Orb by grade and Omen, track actual outcomes and rehearse 10,000 paths. Keep simulated trials separate from the spending record. Use local league exchange data. An optional saved-character comparison works on a disposable copy. See the [Crafting guide](CRAFTING.md) for proof boundaries, examples and supported mechanics.

## 9. Account

Open **Account** with **Alt+9**. Sign in with Path of Exile, load or refresh the roster and preview a character before saving. A first import can set the league. Choose a saved character for Upgrade Check and Crafting, inspect the saved snapshot and use **Sync character** or **Undo**. Signing out leaves local builds available. Use **Preview offline sample** to try the Practice character without a login.

**Sync last character on launch** is off by default. When enabled, the desktop tries once per launch to refresh the last saved character selected in Account, using a matching saved sign-in. Local builds and the offline sample stay offline. The result appears in Account. Quick Loot opens independently.

## Behavior to preserve without extra pages

Port the existing deterministic commands and data contracts as reusable services with CLI or test access. Preserve working aliases and output formats where applicable. Mark the old PoB2 Desktop launcher, response-file listener, alternative desktop sync methods and split updater as superseded. Preserve old data for migration. Do not expose those methods in the new UI.

| Capability | Required behavior |
| --- | --- |
| Character analysis and profiles | Preserve editable preferences, active sets and requirements. Separate equipped totals, isolated stat experiments and compound effects. Avoid double-counting measured DPS. |
| Stash and economy | Preserve explicit text, batch and supplied-image review, tab identity, accepted and pending rows, owned gear, balances, reserves, purchases, runes and reconciliation. Keep unconfirmed quantities unknown. |
| Trade and optimization | Check owned items and budget first. Start across currencies without a price cap. Generate strict Instant Buyout searches for every variant. Include a cheaper compromise and separate future-level options. Preserve saved plans, custom filters, deduplicated queues, withdrawal, links, observation times and final rechecks. Require evidence for live availability. |
| Gear and runes | Compare unchanged, owned and purchased combinations. Include current gear with improved runes. Enforce item identity, requirements, socket capacity, legal augments and reserves. Report best overall, value, cheapest qualifying, shortfalls, coverage and exclusions. Never spend the same stack twice. |
| Crafting and progression | Compare keep, craft and replacement alternatives. Separate incremental gains, supported methods, costs, risks and stop conditions. Preserve unknown odds. Order gear, skills, supports and reachable passive choices by prerequisites and budget using disposable copies. |
