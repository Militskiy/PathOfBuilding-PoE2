# Crafting · proposed after the seven-screen release

**Can I make this exact item from what I have, and how much should I set aside?** Add **Crafting** to the Rust interface of the PoB2 fork after [feature parity](FEATURES.md). Keep **Crafting Bases** as the price browser. Planning is local, league-specific and usable without a character. A character is optional for checking the finished item in PoB2.

**Feasibility.** The editor, local price conversion and guaranteed recipes for a small verified set are practical. Full material coverage is an ongoing data and testing project. Some valid combinations of modifiers are reachable only by chance. The planner can prove selected goals or explain the gap. It cannot force every requested outcome.

## The player experience

1. **Start from an item.** Paste one item JSON into **Crafting → Base item**. Also offer **Plan craft** from a copy in Quick Loot, Loot History, Upgrade Check or Crafting Bases. For a bare catalog base, select item level and confirm the assumed normal, unmodified state. A price observation alone cannot reconstruct an item.
2. **Check the starting item.** Show base, item level, rarity, quality, sockets, restrictions, implicits, prefixes and suffixes. Label Normal (white), Magic (blue) and Rare (yellow) in text. Show each roll next to its range, group and source. Count one hybrid modifier once. Keep the two lines it contributes visible. Show the real item as read-only.
3. **Choose the finished item.** Pre-fill existing modifiers as **Keep**. Allow **May replace** or **Improve** per modifier. Keep means preserve the original modifier and value throughout. Improve means set a final minimum and explicitly allow a change. Use searchable menus for **Add target → stat or modifier → tier or minimum → required or preferred**. Show an exact-value option. Let the player specify explicit-only or total on item, permitted sockets, any final rarity constraint and required free affix space. Show incompatibilities and reasons as selections change.
4. **Find a guaranteed plan** first. Start on this very item with no replacements, destructive steps or assumed retries. Offer a league, optional spending cap in ex or div, material exclusions and protected reserves. Show conflicts immediately. Explain exactly which requirements are proved, which are missing, and why. Never quietly relax a requirement or substitute a new base.
5. **See the steps and cost.** For each step show required item state, material counts, protected lines, range of changes, worst outcome, cost and next action. Follow with the minimum guaranteed finished stats, what can still vary, a shopping list and the total in ex and div. Offer cheaper guaranteed alternatives where available. Highlight the extra cost of a stricter target.
6. **After a real craft**, paste the new item to continue. Reconcile against possible successors and replan. Stop on a mismatch. Require confirmation before recording any expense. Never read clipboard history in this flow, spend materials, modify a saved build or control the game.
7. **Explore random routes** only on request. Keep this panel separate from the guaranteed plan. If no proof exists, offer a smaller target, a different starting item, or the risk panel. Show the difference in stats, risk and price for each alternative. For buying a base or finished item use the existing Instant Buyout workflow, with no initial price ceiling and a live recheck before recommending a purchase.

## A concrete decision

Use ordinary, identified, uncorrupted item-level 73 Magic Rough Greaves with a +20 Mana prefix, +20% Fire Resistance suffix and no sockets. Keep both modifiers. Require at least +80 explicit Life and 34% total Fire Resistance on the item. Allow one rune and assume the normal socket limit. The following **example prices are invented** at 100 ex per div. They illustrate the arithmetic, with no live price or availability claim.

| Step | What changes | Estimated spend | Running total |
| --- | --- | ---: | ---: |
| 1 × [Essence of the Body](https://poe2db.tw/us/Essence_of_the_Body) | Magic becomes Rare. The new Life prefix rolls +80–99. | 3 ex | 3 ex |
| 1 × [Artificer's Orb](https://poe2db.tw/us/Artificers_Orb) | Create one augment socket on the eligible boots. Skip if empty space already exists. | 1 ex | 4 ex |
| 1 × [Desert Rune](https://poe2db.tw/us/Desert_Rune) | The armour effect contributes 14% Fire Resistance. The suffix stays at 20%. | 2 ex | **6 ex · 0.06 div** |

The rule set proves the minimum +80 Life and 34% total Fire Resistance for this example. **Raise Life to +90** and the first step can miss by 10. A [Greater Essence of the Body](https://poe2db.tw/us/Greater_Essence_of_the_Body) gives eligible boots +100–119. At an illustrative 12 ex for that essence, the guaranteed plan costs **15 ex · 0.15 div**. **Raise Life to +110** and the greater roll can miss too. This route loses its guarantee. Excluding rune contributions also breaks the Fire Resistance proof. Neither result rules out another method.

An [Omen of Dextral Exaltation](https://poe2db.tw/us/Exalted_Orb) restricts the side of an addition. A specific Fire Resistance suffix still needs proof that every legal result meets the target. For a normal level 73 Greatsword, display its native melee strike range implicit without counting it as a prefix or promising a damage roll. For a rare item, start from all of its occupied groups and skip Magic-only recipes.

## Input and rules

Accept a versioned assistant item JSON and add named adapters for verified export formats. Show an example next to the paste box. Validate size, nesting, keys, IDs, numeric ranges and state consistency. Treat names and text as inert data. Drop account and unrelated inventory fields. Invalidate the previous result on any edit. Stop for unresolved identification, ambiguous line grouping, missing item level or unsupported special states. Never silently assign a clean base to an incomplete export.

- **Item** holds base ID, class and tags, level, rarity, exact rolls with source and group IDs, quality, implicits, occupied affixes, enchantments, sockets and augments, fractures, other special flags and pending effects. Derive limits by class and patch. Recalculate after each transition. Preserve unknown lines visibly.
- **Goal** holds protected identities, hard predicates and optional preferences. Track the contributor of each stat. A rune can satisfy an item-total target when allowed. Count it only once. A suffix-specific target needs an actual suffix. Keep a separate view of socket-free upgrade deltas.
- **Action** defines prerequisites, compatible combinations, consumed materials, choice points, possible outcomes, and provenance. Distinguish the complete set of possibilities from a probability model. Model an Omen and the operation that consumes it together. Include removal, failure, destruction, changes to rarity, occupied groups, locks and the next legal actions.
- **Evidence** records the game patch, rules version, PoB2 data revision, source and verification fixture. Pin currency prices separately so a price change can reprice a valid plan. A changed item, target or rule invalidates the proof. A change to a binding cap or stock requires a fresh affordability check.

## What qualifies as guaranteed

A guarantee covers **every required target together on the original item**. It is conditional on a validated starting state, applicable rules, and the player following the steps. A price estimate is always separate. A 99.99% route stays in the risk panel.

| Result | What the player sees |
| --- | --- |
| Already satisfied | No steps, zero additional spend. |
| Guaranteed | Every legal outcome finishes inside a stated step bound, including worst rolls and adverse removals. Each branch preserves every Keep lock. |
| Conflicting requirements | Name the contradiction, such as a fixed modifier occupying the only allowed group for a different required modifier. Give the smallest change that would resolve it. |
| No guarantee found | State the searched methods, depth, exclusions and any counterexample. An exhaustive search in this subset speaks only for that subset. |
| Incomplete check | Identify missing item data, unverified rules, cancellation, time limit or excessive branching. Do not equate this with impossibility. |
| Cost unknown or over cap | Keep the outcome proof visible. Mark the route unaffordable or unpriced and exclude it from plans certified to fit the budget. |

Use Rust for rule evaluation and search. Use the fork's Lua engine on disposable builds to evaluate a short list of finished items when requested. A good PoB2 result alone says nothing about reachability.

1. Reject impossible combinations and calculate which goals already hold. Index eligible actions by item state. Try forced additions, socket choices and other small deterministic transitions first.
2. Use a bounded AND/OR search. At a player decision one legal action suffices. At a random event every outcome must have a proven continuation with a smaller remaining step count. Different continuations may depend only on what the player can observe. Where outcomes look identical, require a common safe next step. Reject empty, incomplete or unresolved outcome sets for proof.
3. Group outcomes only when all affected targets, locks, costs and future legal actions agree. Intervals can prove a monotone minimum. Test thresholds and split intervals when a later choice depends on the roll. Track a remaining budget, inventory and reserves per branch. No cycle or unbounded retry constitutes a guarantee.
4. Save the complete decision tree and independently replay its preconditions, consumption, full outcome coverage and final predicates. Include a witness for failed candidate routes. A known safe path can be shown when other methods are unverified. Restrict any cheapest claim to the fully searched and priced scope.
5. Prefer the lowest worst-case spend among guaranteed plans at fixed quotes. Then prefer fewer steps and better optional outcomes. Cache by item, goals, rules, remaining resources and search bound. Support cancellation and discard obsolete responses. Display the scope even when a plan succeeds.

## Materials and prices

Build a versioned register from [RePoE](https://repoe-fork.github.io/poe2/), the fork's generated data, material descriptions and verified examples. The local 1.0.0.5.3 export has 82 released base records tagged `essence`, 50 in class `Omen` and 13 tagged `catalyst`. These are counts of catalog records. Each interaction still needs verification. Cover the full patch inventory over time, including ordinary and upgraded currencies, Essence tiers, Omens, quality, sockets, runes, other augments, catalysts, special crafting systems and destructive finishes. Include interactions, exclusions, non-tradable inputs and league-specific costs.

The first data check matched all 82 Essence IDs by exact metadata path against PoB2 0.28.0 `src/Data/Essence.lua`. Of those, 29 had a Boots mapping. The two example mappings resolve to `IncreasedLife6` and `IncreasedLife7` in the same `IncreasedLife` group. Their numeric ranges come from `mods.json`. Read the armour effect from `augments.json` and check the [boots rune table](https://poe2db.tw/Boots_str). This join provides candidate effects. It still needs separate checks for rarity, allowed combinations, removals and preservation.

Maintain per-method evidence for **listed**, **eligibility checked**, **all outcomes covered**, **odds known or estimated** and **priced**. Expose relevant omissions on each plan. Diff the inventory on every patch and disable affected proofs until revalidated. Reuse the fork's [engine update and rollback](ENGINE.md) path for compatible data where practical.

Use one league and a dated [Currency Exchange](FEATURES.md#6-currency-exchange) snapshot. Preserve native counts, units, source, conversion path, spread and age. Show historical averages, manual quotes and live evidence distinctly. Flag quotes older than 24 hours. Never discard unknown costs, invert a missing rate, mix leagues or assume market depth. Keep gold fees and unpriced resources in separate units.

- Sum **quantity × ex per material** without rounding. Divide by **ex per div** for Divines. If the conversion is missing, keep the Exalted result and mark Divines unknown.
- Show the full consumed value and the extra shopping cost after available stock and reserves separately. The starting item is owned. Show its opportunity value separately. Charge for replacement bases, resets and lost resources in routes that allow them.
- For a fixed recipe, add the costs directly. For conditional routes, show the min and max path totals at these quotes and branch-specific shopping lists. A hard cap must cover every required branch. Price or stock uncertainty prevents a budget guarantee. Reprice without implying any listing will remain available.
- For random routes, define stop conditions before estimating anything. Include failed attempts, inspection points, exhaustion and the chance of losing the starting item. Use exact probabilities for small known distributions. For larger verified models, use seeded simulation with recorded trials, uncertainty and sensitivity to weights and prices. Report success within the cap, average spend through stopping, median and 90th-percentile cost to success when supported. Leave unreached percentiles explicitly unreached. Never drop failed runs from the denominator.
- [Craft of Exile describes its PoE2 weight estimates](https://www.craftofexile.com/weightings?game=poe2). Label modeled odds and assumptions. When odds are missing show the cost per attempt and a cap only. A separate hypothetical calculation may use a player-supplied probability. For example, at an assumed independent 10% chance and 10 ex per fully reset attempt, 22 attempts cost at most 220 ex and succeed with probability `1 − 0.9²² ≈ 90.15%`. This requires a reproducible starting state on every attempt. It never certifies a guarantee.

## Sequence and acceptance gates

| Phase | Deliverable | Review before continuing |
| --- | --- | --- |
| 1. Editor | JSON import, three rarities, grouped affixes, Keep locks, target menus and scope | Normal Greatsword implicit, magic hybrid, rare full groups, unsupported flags, ambiguous and malformed JSON, no mutation |
| 2. Guaranteed crafts | Start with boots, supported Essences, sockets and runes. Include the price breakdown. | Reproduce 80, 90 and 110 Life examples, pre-existing socket, missing quote, occupied group, wrong class, swapped currency direction and stale data |
| 3. More materials | Expand action inventory and bounded adaptive plans | Exhaustively compare small hand-enumerated trees. Reject an adverse branch, invisible branch choice, destructive effect, invalid Omen pairing, repeated state and patch mismatch |
| 4. Risk and value | Opt-in estimates, alternative bases, replacement comparison and optional PoB2 evaluation | Compare to exact small cases, missing weights, retry cost, cap failures, scarce materials and Instant Buyout rechecks |
| 5. Patch maintenance | Publish per-patch coverage and reviewed exceptions | Diff additions and removals, quarantine unknown rules, re-run fixtures, verify rollback and saved-plan invalidation |

Use one typed request and result for the UI, Markdown and JSON. Include starting fingerprint, rule versions, inputs, proof status, unmet predicates, methods considered, steps, alternative outcomes, cost basis and uncertainty. Keep planning independent of AI. Measure first preview, solve and reprice times on representative machines before setting performance targets.
