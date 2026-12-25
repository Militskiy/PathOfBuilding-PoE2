# Character, stash and planning commands

These local tools use the same executable, calculator, saved builds and player database as the seven desktop pages. A plan describes possible actions. Only explicit recording commands save observations, purchases or changes to a character.

## Try a synthetic build

Run from the fork root in PowerShell after [building](BUILD.md). Set `$app` to the full executable path. The example uses a fresh temporary home. The executable starts with the desktop when given no command. Pipe console results through `ConvertFrom-Json` to inspect them.

```powershell
$demo = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
$base = @('--home', $demo)
$who = @('Sample', '--league', 'Practice')
& $app @base sync Sample assistant/fixtures/demo.pobxml --league Practice --new-only --estimates
& $app @base level @who 65
& $app @base profile @who --file assistant/fixtures/progression-profile.json
& $app @base show @who
& $app @base analyze @who --skill 'Blade of Night'
& $app @base currency --league Practice --tab Currency --set ex=8 div=2
& $app @base stash import --league Practice --tab Rings --file assistant/fixtures/ring.txt
& $app @base stash review --league Practice --batch 1 --raw
& $app @base stash accept --league Practice --batch 1 --only 1
& $app @base owned @who --slots 'Ring 1' 'Ring 2' --estimates
```

The example imports a local PoB2 build as a snapshot. A compatible signed pack enables measured comparisons. `--estimates` explicitly requests an item-only estimate where supported. The account flow in [Upgrade Check](GGG.md) imports a complete build without this intermediate file.

- `builds --folder DIR` lists XML exports under the selected folder. With no folder, only the assistant home's `imports` directory is searched. `sync NAME --league LEAGUE` without a file requires exactly one matching file stem there. No external installations are scanned.
- `character-page NAME --league LEAGUE --stdin` saves an optional matching poe.ninja bookmark from standard input. Use `show --raw` to inspect it or `character-page NAME --league LEAGUE --clear` to remove it. This command never opens the page, reads profile settings or links an account.
- `start` creates a manual character, optionally with `--file` for JSON notes. Partial gear cannot support measured claims. `show --raw` includes local equipment text. `history` lists edits. A manual `level` or `equip` report takes precedence in its active set. Use `--use-import` on the same command to clear it. A later sync can confirm a report or surface a conflict.
- `profile --file` replaces explicit `weights`, `baseline` and `minimums` maps. For example, `{"weights":{"life":0.2},"minimums":{"fire":70},"baseline":{"fire":60}}`. Active weapon bases, skills and known passive labels contribute to inferred preferences. An optional `sync --passives` file maps passive IDs to names. `analyze` reports actual totals and control-checked one-modifier experiments separately. Measured DPS takes precedence over offensive roll scores.
- `loot` scopes recorded versions to the selected character. Supply `--file`, a saved `--batch`, IDs, a recent count or an explicit history request. `--loot-id` and `--recent` replay the saved character or league-wide Quick Loot versions read-only. Use `--offline` to avoid provider work, `--private` to avoid recording, or `--record` to save changed observations. `equip` accepts a file, loot identity, purchase ID or explicit empty slot.
- `stash import` stages entries for review. Supply a file, an explicit clipboard history request or an image. `accept --only` uses one-based review indices. `discard` removes the pending batch from consideration. `list --scores` shows accepted items. `remove --id` acts on one accepted identity. `currency --history` shows absolute tab balances and corrections. A blank cell never clears a prior balance.

## Supplied images

Use `stash import --league Practice --tab Currency --image FILE`. Auto detection recognizes a currency panel at 867 × 962 pixels, runes at 856 × 856 and essences at 832 × 884. For a scaled panel supply `--layout currency`, `runes` or `essences` and optionally `--crop X Y WIDTH HEIGHT`. Flexible slots need matching local references. Uncertain positions stay in the review. Text images use Windows OCR with `--layout text`, subject to installed Windows language support. Check every staged result. No screen polling, live game access or image uploads are involved.

## Compare offers

Continue in the same synthetic home.

```powershell
& $app @base trade-plan Sample maps --league Practice --slots Boots Gloves --future-level 75 --balance ex=8 --reserve ex=3 --cap 5 --estimates
& $app @base offer Sample maps guard --league Practice --file assistant/fixtures/progression-gloves.txt --price 2 --currency ex --slots Gloves
& $app @base offer Sample maps step --league Practice --file assistant/fixtures/progression-boots.txt --price 3 --currency ex --slots Boots
& $app @base search Sample maps --league Practice --queue
& $app @base search Sample maps --league Practice --links guard step
& $app @base rank Sample maps --league Practice --exhaustive
& $app @base optimize Sample maps --league Practice --no-speed-loss
& $app @base progress @who --search maps --skill 'Blade of Night' --to-level 75 --support-sockets 2 --options assistant/fixtures/progression.json
```

The example treats Trial Guard as a 2 Ex purchase. Paying for the gloves and the gem leaves too little for the boots. To reproduce the five-action fixture, make the gloves an owned option and repeat the plan. The supplied profile assigns a weight of 0.1 to evasion. With the verified development pack the result spends 5 Ex, protects 3 Ex and gains 91 life and 25% movement beyond leveling.

```powershell
& $app @base stash import --league Practice --tab Gear --file assistant/fixtures/progression-gloves.txt
& $app @base stash accept --league Practice --batch 2
& $app @base progress @who --search maps --skill 'Blade of Night' --to-level 75 --support-sockets 2 --options assistant/fixtures/progression.json
```

- `trade-plan --preview` leaves an existing shortlist intact. An explicit `--replace` starts over. `search --file` imports a supplied plan. Replacing an existing label requires `--replace` and removes that plan’s previous offer history. Use `search --filters` with a slot-keyed patch such as `{"Boots":{"minimums":{"life":50,"speed":null}}}`. A null minimum removes the default. Review uncapped Instant Buyout links first. Price ceilings, compromises and later-level searches stay separate.
- A pasted ask is a comparison input. For reviewed market results supply the original decoded-result URL with `offer --url`. Use `--update` for a newer ask on the same item, `--withdraw` to retire it. `search --checked URL --matches COUNT` records a recent visible count for an exact planned query. An empty result invalidates older matching offers. Neither the generated URL nor a fresh count proves current availability. Recheck finalists yourself before buying. The app never submits a trade.
- `--balance` supplies absolute spending limits. With no override the plan can use tracked stash counts. `--reserve` protects a minimum balance. `--rate div=300 --rates-at UTC_TIMESTAMP` supplies a dated conversion into the selected unit. `--convert` permits a hypothetical exchange. Missing prices and missing rates stay distinct. The optimizer accounts for stacks spent as materials and currency together. Use `rank --use-cached-rates` for a single offline comparison with one Scout observation. It preserves the originally selected currencies and replaces the rates only for this run. `rate_info` identifies the snapshot and the saved observation date. Custom rates outside Ex, Divine and Chaos require the original plan.
- `rank` compares item replacements with sockets ignored in changed slots. `loadout` includes unchanged gear, available purchases and owned items, legal rune layouts and purchased upgrades. Use `--protect`, `--keep-stock`, `--minimum`, `--buffer`, `--no-speed-loss`, `--stock` and `--material-price` to constrain it. Replacing a rune or adding a socket needs the corresponding switch. `optimize` returns both reports.
- Check `coverage` before using a recommendation. Normal searches examine up to 100,000 tuples and simulate at most 128 shortlisted alternatives by default. Estimates assess every affordable tuple within the scan limit. `--exhaustive` lifts both search limits and can be expensive. Measurements run in batches. The report retains winners and counts across all assessed combinations, with up to 1,024 detailed examples each of comparisons and failures. Missing detail and omitted calculations have separate counters. Incomplete searches and failed simulations carry warnings.
- After an actual purchase, `purchase Sample maps guard --league Practice --paid ex=1 --equip Gloves` records the reported payment, optional equipment change and original ask. `purchases` shows receipts. Use `--unavailable ID` or `--available ID` to reconcile them. Receipts leave the wallet unchanged. Record new wallet counts separately.
- `rune Sample Boots --league Practice --name "Desert Rune" --add-socket` records a reported socket change. Pass a socket number and `--replace` to replace an occupied socket. Old and new versions cannot be counted as separate inventory. Ordinary rune plans exclude bases with special jewel sockets and ambiguous base names such as Montante.

## Craft and progression

`craft Sample assistant/fixtures/craft-boots.txt --league Practice --slot Boots --search maps` compares keeping, crafting and replacing the item. The indexed [local catalog](MARKET.md) supplies eligible modifier groups. The service checks supported Augmentation, Exalted, side-restricting Omen and selected Essence methods. It compares low and high incremental rolls, flags unknown odds and reports when to stop. A fully affixed rare cannot accept another ordinary affix. Unsupported versions and ambiguous modifiers limit the result. The `replacement_search` section includes separate coverage, errors and rankings for owned and listed replacements, plus budget shortfalls. `alternatives.buy` prefers a current comparable replacement within one attempt. `replacement_in_budget_units` uses the attempt currency. The [future planner](CRAFTING.md) is a separate proposal.

`progress` accepts a saved search or selected slots and optional supplied gem, support and passive choices. It verifies active gem identity, levels, resources, connected paths, requirements, support families, confirmed sockets and cumulative affordability. The bounded plan compares disposable builds at the same level. Review reported risks, deferrals and the level-only control. Estimate-only suggestions do not establish a measured action sequence. Planning never allocates a passive, consumes a material or updates a saved build.
