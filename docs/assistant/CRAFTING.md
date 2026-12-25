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

## Greatsword worked example

Start with a normal Greatsword. Preserve its 25% melee strike range implicit. The original item-level 73 example can roll one of these six ordinary T1 affixes. A new item-level 82 or higher example can roll all six. Its character requirement is a separate value. Use the [two-handed sword modifier table](https://poe2db.tw/us/Two_Hand_Swords) and the pinned RePoE pool for this exercise.

| Slot | Required T1 | Effect | Minimum item level |
| --- | --- | --- | ---: |
| Prefix | Merciless | 170–179% increased Physical Damage | 82 |
| Prefix | Dictator's | 75–79% increased Physical Damage and +175–200 Accuracy Rating | 81 |
| Prefix | Flaring | Adds 34–51 to 58–86 Physical Damage | 75 |
| Suffix | of Celebration | 26–28% increased Attack Speed | 77 |
| Suffix | of War | +5 to Level of all Melee Skills | 81 |
| Suffix | of Unmaking | 57–66% increased Critical Hit Chance | 73 |

These are six distinct modifier groups. The hybrid contributes two lines from one prefix. Require a T1 roll in every group. No perfect numeric value is assumed. The low and high endpoint items measured in PoB2 0.28.0 at zero quality without runes have 789.39 and 935.04 local physical DPS, respectively. These are weapon stats.

### The order and its failure paths

1. **Check the base.** Stop if ilvl is under 82. On an eligible new normal example, try a Perfect Orb of Transmutation. Accept any requested T1 physical prefix. Only an opening miss allows a fresh base. Count every replacement. Keep the failed item separate.
2. **Add a suffix.** Use a Perfect Orb of Augmentation on the accepted one-prefix Magic sword. Accept any requested T1 suffix. On a miss, the only suffix can be removed with [Omen of Dextral Annulment](https://poe2db.tw/us/Omen_of_Dextral_Annulment) and an Orb of Annulment. Check the selection before use. Repeat on the same sword. A plain Annulment risks the prefix.
3. **Go Rare.** Use a Perfect Regal Orb on the two keepers. Check either side for a missing T1. On a miss, apply the recovery rule below. A Rare sword stays on the Rare path.
4. **Fill the next two slots.** Prioritize prefixes with [Sinistral Exaltation](https://poe2db.tw/us/Exalted_Orb) while both sides are open. Once prefixes are full, skip that Omen. Start with Perfect Exalted Orbs in this rehearsal and compare cheaper grades per step. At four or more keepers, an optional [Fracturing Orb](https://poe2db.tw/us/Fractured_Modifiers) can lock a random eligible line if every current value is acceptable. Never select which affix was locked until the result is known.
5. **Recover each Rare miss before adding another line.** If the miss is the only removable affix on its side, use the matching Annulment Omen and an Annulment Orb. Otherwise, when it alone has the lowest eligible modifier level, use [Whittling](https://www.poe2wiki.net/wiki/Omen_of_Whittling) and a Chaos Orb. Re-evaluate the replacement on either open side. If only a side-specific minimum isolates it, the Whittling and Erasure combination is simulator evidence only. Require a unique in-game highlight of the unwanted modifier. Never resolve a tie by guessing.
6. **If removal is unsafe, pause.** The expensive optional fallback is a [Hinekora's Lock](https://poe2db.tw/us/Stackable_Currency) preview of an ordinary Annulment. Apply only if it removes exactly the unwanted line. On a bad preview stop, or accept a verified Divine reroll of values within the same tiers before paying for another preview. Lock previews and permanent fractures behave differently. A [tier-upgrading Forgemark](https://poe2db.tw/us/Upgrading_Forgemarks) cannot be used above item level 35. A normal [Forgemark](https://poe2db.tw/us/Forgemarks) can permanently lock an unwanted reroll.
7. **Finish the last slot.** From five ordinary keepers and one open slot, the default route uses a Preserved Jawbone, then the Well of Souls. Take the exact missing T1 if offered. Otherwise use Abyssal Echoes once if available, or clear only the marked [Desecrated modifier](https://poe2db.tw/us/Desecrated_Modifiers) with Omen of Light and an Orb of Annulment, then retry. Stop on missing or ambiguous marking. Never desecrate a full item in this route. The separate Exalted Orb preset models an ordinary-pool addition for comparison.
8. **Verify all six tier identities.** No step after accepting the opening prefix restarts the item. These instructions guarantee the completion check. Random rolls can still miss indefinitely. Stop when the budget is exhausted or the live item differs from the model.

### Odds for a particular action

Compute a distribution for the current item, currency and active Omen. Drop occupied groups and closed sides. Apply the [minimum modifier level](https://poe2db.tw/us/Minimum_Modifier_Level) for the chosen [currency grade](https://poe2db.tw/us/Stackable_Currency). Keep the best accessible tier when a floor would exclude a whole family. Sum eligible mass within a family for **any tier**, divide the one tier's mass by the full pool for **that stat and tier**, and divide by the family mass for **that tier given the stat**. Show a separate even-side-first sensitivity estimate if both sides are open.

For the ilvl 82 example with all three target prefixes, +5 melee skills and T1 crit chance, only a suffix is free. The first model has 81 eligible tiers for a plain Exalt. Attack speed contributes 5,300 of 59,675 relative units and its T1 contributes 100. The table shows two estimates in the same order for each grade.

| One use | Any attack speed | T1 attack speed per use | T1 given speed | Example ex cost |
| --- | ---: | ---: | ---: | ---: |
| Ordinary Exalted Orb | 8.88% / 8.07% | 0.168% / 0.152% | 1.89% | 1 |
| Greater Exalted Orb | 4.24% / 3.86% | 0.326% / 0.297% | 7.69% | 5.9646 |
| Perfect Exalted Orb | 1.35% / 1.23% | 0.451% / 0.409% | 33.33% | 536.5898 |

The primary model uses [community estimates from Craft of Exile 2 via ExilePact2](https://github.com/S-Borkowski/ExilePact2/blob/main/apps/crafting-helper/data/weight-overrides.json), data patch 1.0.1.1, read 24 December 2026. Seven of the 161 sword tiers may use default values. The sensitivity case uses [POE2_HTC inferences from related weapon classes](https://github.com/Dboire9/POE2_HTC/blob/main/docs/refresh-1.0.0-inferred-weights.md). The tables differ on 37 tiers. This comparison measures model dependence. Neither source establishes official probabilities. Never treat eligibility flags as weights. Recheck the [interaction evidence](https://github.com/S-Borkowski/ExilePact2/blob/main/docs/crafting-helper/crafting-mechanics.md) against the active patch.

Use the Conquerors of Wraeclast snapshot from 25 December 2026 at 16:00 UTC, 335.80616 ex per div, for reproducibility. The optional 10,000-path rehearsal includes up to 250 paid actions per path. It pauses at a Lock or an unverified combined removal. The six-slot simulation explicitly uses an Exalted Orb for the last addition because reveal probabilities are unknown. Report mean, median and 90th percentile of **spend through stopping**, including unsuccessful paths. Keep extra bases unpriced until a price is supplied. No forecast implies that repeated Exalts can be applied to a full item.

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
