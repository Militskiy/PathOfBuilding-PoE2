# Building PoE2 Optimizer

Use Windows x64, Rust 1.100.0 for the x86_64-pc-windows-gnu host, MinGW-w64 GCC and windres. Set the toolchain directory on the build shell's PATH. Use a short build directory for Cargo on Windows. The desktop and its private calculator worker share `poe2-optimizer.exe`. The Rust library keeps its `pob2_optimizer` name. Use the [delivery guide](DELIVERY.md) to generate the Windows ZIP with independent trust for application and calculator updates.

The [upstream instructions](../../CONTRIBUTING.md) cover the original PoB2 build and Lua tests. Run checks from the repository root. Select the native workspace with `--manifest-path assistant/Cargo.toml`. Keep all test data synthetic.

## Baseline checks

```powershell
git status --short --branch
git remote
git rev-parse HEAD
git diff --check
docker compose run --rm busted-tests
```

The Docker command requires a running daemon. For a local alternative, use [the upstream test instructions](../../CONTRIBUTING.md#running-tests), a disposable export of `.busted`, `src`, `runtime/lua` and `spec`, and empty user and temporary directories. Use the LuaJIT revision and test tool versions pinned in the fork's [Dockerfile](../../Dockerfile). The original helper starts with `#@`. A newer standalone interpreter can reject this first line before any test has run. The signed assistant host already strips the initial directive when compiling verified modules. Keep upstream files unchanged.

Run the following at the exported root with the test-only interpreter and modules on the test process's paths. The Busted configuration loads the headless helper and uses the repository's normal tag exclusions.

```powershell
$env:CI = "true"
busted --lua=luajit
```

On Windows the upstream graphics stubs return an empty script path. This makes the mocked sign-in tests attempt to write `/Settings.xml`. Keep the test process unprivileged. To direct those writes into the disposable export, put the following in `isolated.lua` beside its `.busted` file. This helper is for the test environment only.

```lua
dofile("HeadlessWrapper.lua")
assert(main and main.userPath == "/", "Use a fresh disposable export")
main.userPath = "./"
```

At fork revision `c14083d`, deleting the final item or skill set can leave an error prompt for later tests. Record the full result first. To check for cross-file effects, run each of those two files and the remaining tests in separate interpreter processes. Together these three commands run the default selection once. The helper path is relative to the configured test directory `src`.

```powershell
busted --lua=luajit --helper=../isolated.lua ../spec/System/TestItemsTab_spec.lua
busted --lua=luajit --helper=../isolated.lua ../spec/System/TestSkillsTab_spec.lua
busted --lua=luajit --helper=../isolated.lua --exclude-pattern=TestItemsTab_spec.lua --exclude-pattern=TestSkillsTab_spec.lua
```

See [verification](VERIFICATION.md) for the corresponding embedded checks and [progress](PROGRESS.md#upstream-lua-checks-on-windows) for actual results. Do not start another desktop or download player data to run tests.

## Reference measurements only

In a disposable copy with only source modules, synthetic examples, the benchmark scripts, README, poe2.py and test_character_import, test_quick_loot, test_exchange, test_market_speed and test_loadout, use an empty POE2_HOME. The development reference remains external to this repository.

```powershell
python -I -m unittest discover -s tests -v
python -I poe2.py --home <isolated-home> --help
python -I bench.py
```

The last invocation was a local timing harness. Reproduce it by calling scripts.benchmark_quick_loot.fixture(home) once to seed eight blades and their dated asks. Before each trial copy seed.sqlite3 over the disposable assistant.sqlite3. Run this command 25 times with a fresh process and 25 times in memory with the same arguments passed via sys.argv to cli.main and stdout captured.

```powershell
python poe2.py --home <isolated-home> quick-loot --league Practice --file <isolated-home>/drops.json --record --offline --table
```

Measure from immediately before launching or calling to the complete table on stdout. Verify the 10.5 Ex leader and eight links. Take the median and the 24th sorted duration for p95. Exclude fixture setup. These Python steps are historical comparison instructions only.

## Engine builds and tests

Use Rust 1.100.0 and Cargo.lock. On the GNU toolchain put the MinGW-w64 bin directory first and MSYS make on PATH. Use a fresh, private key directory outside the repository. The following generates local development trust. It does not publish or install a release. Keep the same key directory for compatible pack rebuilds. The player executable receives only the public verification key. Existing maintainers should explicitly select their established development keys when testing a compatible update. A new directory creates new trust.

```powershell
$env:PATH = "C:\msys64\mingw64\bin;C:\msys64\usr\bin;$env:PATH"
$manifest = 'assistant/Cargo.toml'
$keys = Join-Path $env:LOCALAPPDATA 'PoE2OptimizerDevelopmentKeys'
$env:CARGO_TARGET_DIR = Join-Path $PWD 'assistant/target'
if (!(Test-Path -LiteralPath $keys)) {
    cargo run --manifest-path $manifest --release --locked --example pack -- keygen $keys
}
$env:POB2_ENGINE_PUBLIC_KEY = (Get-Content -Raw -LiteralPath "$keys/public.hex").Trim()
$bin = Join-Path $env:CARGO_TARGET_DIR release
./assistant/scripts/New-EnginePack.ps1 -KeyDirectory $keys -Output "$bin/baseline.pack"
cargo build --manifest-path $manifest --locked --release
& "$bin/poe2-optimizer.exe" --self-test
cargo fmt --manifest-path $manifest --all --check
cargo check --manifest-path $manifest --locked --all-targets
cargo test --manifest-path $manifest --locked --workspace
cargo clippy --manifest-path $manifest --locked --all-targets -- -D warnings
$env:POB2_TEST_PACK = "$bin/baseline.pack"
cargo test --manifest-path $manifest --locked --release --lib repeated_real_comparisons -- --ignored
```

For a pack-only update, rerun New-EnginePack with a clean reviewed checkout as Source and its pinned Revision. The packer checks Git blob identities after normalizing CRLF. It signs SHA-256 digests, the source list and revision metadata with Ed25519. The host verifies the envelope before decompressing bounded, independent zlib members into memory. Lua can read only this verified map. No pack directory is added to the native library search path. The calculator has no network or disk loader, no upstream OAuth module and no upstream update service.

The following test uses isolated sources from the two listed release tags. Supply their root paths in $older and $newer. The Git trees must be available in the repository. Do not copy player settings or runtime binaries.

```powershell
$pack = './assistant/scripts/New-EnginePack.ps1'
& $pack -KeyDirectory $keys -Source $older -Version 0.27.0 -Revision fe64d19f40608af7595d4a737441c7651aa33e2f -Output "$bin/0.27.0.pack"
& $pack -KeyDirectory $keys -Source $newer -Version 0.28.0 -Revision e149e23ace8f0af29a50b385d0703c28b3b74701 -Output "$bin/0.28.0.pack"
[IO.File]::WriteAllText("$bin/broken.lua",'function calculate() end')
& $pack -KeyDirectory $keys -Version broken -Bridge "$bin/broken.lua" -Output "$bin/broken.pack"
& "$bin/poe2-optimizer.exe" --engine-audit "$bin/0.27.0.pack" "$bin/0.28.0.pack" "$bin/broken.pack"
```

Use a dedicated development key for these tests. Never ship tests, the pack builder, the deliberately broken candidate or the key directory. Without a trusted public key an ordinary Cargo build can still run independent functionality. Engine operations fail closed.

## Offline Quick Loot and history

With the release binary above, start the desktop without arguments. Select a league first. The initial view reads stored drops only. A Check drops action reads Windows history once when Clipboard history is selected. Use Last N copies, Item file, Pending batch or Recent drops to change the source. Save new items skips identical history copies already recorded. Regrade all & save preserves existing IDs. Private suppresses history lookups and persistence. Read only allows matching saved versions without writes. No prices or links suppresses all valuation work. The prices and grade are independent. Select a name to inspect effects, salvage hints and a search. Select its price to open an Instant Buyout link. These are asking prices and never evidence of a sale or stock.

For an isolated test from the root, use a unique home and only the supplied synthetic files.

```powershell
$app = Join-Path $bin 'poe2-optimizer.exe'
$data = Join-Path $PWD 'assistant/.local' ([guid]::NewGuid().ToString('N'))
& $app --home $data quick-loot --league Practice --file assistant/fixtures/eight.json --record --offline --table
& $app --home $data ql --league Practice --file assistant/fixtures/greatsword.txt --private
& $app --home $data loot-history --league Practice --query Blade --table
& $app --home $data quick-loot --league Practice --recent 8 --offline --desktop
& $app --home $data item assistant/fixtures/ring.txt --league Practice
& $app --home $data loot-rules --type boots
cargo build --manifest-path $manifest --locked --release --example quick_bench
& "$bin/examples/quick_bench.exe" "$bin/poe2-optimizer.exe"
```

The ql shortcut defaults to brief recorded checks. The accompanying ql.ps1 uses chat output. Passing a file replaces the history request. Markdown and structured results preserve numeric sorting values and original units. The companion equipment sheet is saved only for explicit recording and excludes currency stacks. Quick-compare accepts two saved IDs and a league. Use --spent-ex only to explicitly report a crafting cost. No wallet mutation follows. Storage lives under LOCALAPPDATA/PoB2-optimizer/v1 or the chosen --home directory. A missing read-only database uses an in-memory schema.

For a reviewed sample, use loot-prices with the league, key, full Instant Buyout URL, --observed-at with time zone or --seen-now, and --asks ex=10 ex=10 ex=11. Use --matches 0 only for a verified empty result. Add --broader with the matching relaxed link. The app preserves observation history, treats 15 minutes as the review threshold and hides 24-hour-old ballparks. The local adapter uses the supported PoB2 filter IDs and a relaxed preset adapted from Exiled Exchange 2. See assistant/third_party/Exiled-Exchange-2.LICENSE.

## Character and gear checks

Use a signed pack matching the included bridge. Install it next to the executable as `baseline.pack`. Keep `POB2_ENGINE_PUBLIC_KEY` set while compiling Rust. Use a fresh isolated home for these examples.

```powershell
$env:POB2_TEST_PACK = (Resolve-Path "$bin/baseline.pack").Path
cargo test --manifest-path $manifest --locked --release --test calculator
cargo test --manifest-path $manifest --locked --test characters
& $app --home $data account-session
& $app --home $data character-sync Example --league Practice --fixture assistant/fixtures/complete.json --preview
& $app --home $data character-sync Example --league Practice --fixture assistant/fixtures/complete.json
& $app --home $data character-list --league Practice
& $app --home $data simulate Example --league Practice --skill Fireball
& $app --home $data quick-loot --league Practice --file assistant/fixtures/ring.txt --record --offline --no-prices
& $app --home $data gear-check Example --league Practice --recent 1 --estimates
& $app --home $data gear-check Example --league Practice --loot-id 1 --table
```

Open Account (Alt+9) and choose Snapshot details or the review button for its complete timestamp, manual slot conflicts and saved warnings. To start fresh, choose Preview offline sample to try the signed calculator without network access. The Practice fixture is kept separate from account links. Save it, check some drops, select saved items and choose Compare. Stats only gives parsed item differences without simulation. Measured results show the equipped totals and compare the changed slots without socket bonuses. Open an item for requirements, defenses, sustain and planned socket effects.

The regular Windows tests exercise saved selection and offline restarts. The [portable check](DELIVERY.md#clean-install-and-upgrade-tests) also drives the **Sync last character on launch** checkbox with the keyboard. It uses a simulated saved sign-in and a signed calculator to verify a direct character refresh, a rejected import and a selection change during download. Keep live credentials out of these tests.

`build-sync NAME --league LEAGUE --file PATH` previews a local build. Repeat with `--apply RECEIPT` to commit that exact preview. Use `--undo` instead of an input to restore the previous snapshot. `sync NAME PATH --league LEAGUE` is a direct local import. `--estimates` permits local XML when a calculator is unavailable. The application never follows an external desktop or discovers account settings.

## Catalog and prices

See [market setup](MARKET.md). Run from the repository root with the release executable and an empty test home. The historical example checks missing coverage and expiry without a provider.

```powershell
$league = 'Training Ground'
& $app --home $data market-refresh --league $league --snapshot assistant/fixtures/market.json
& $app --home $data market-status --league $league
& $app --home $data market-uniques --league $league --query Headhunter --table
& $app --home $data market-quote --league $league --code div --buy 330 --sell 320
& $app --home $data market-exchange --league $league --query div --table
& $app --home $data market-quote --league $league --code div --automatic
```

With a local RePoE set, use `catalog index PATH`. The directory holds base_items, mods, mods_by_base, stat_descriptions, augments, uniques, skills and source as JSON files. The source record identifies the version. An explicit `catalog refresh` obtains the same inputs from the network. The optional full-index audit requires the populated home.

```powershell
& $app --home $data lookup base Greatsword --limit 1
& $app --home $data affixes Greatsword --level 73
& $app --home $data market-bases --league $league --query Greatsword --level 73 --quality 20 --sockets 2
$env:POB2_TEST_CATALOG_HOME = $data
cargo test --manifest-path $manifest --release --test markets --locked --offline -- --nocapture
```

The desktop uses all loaded rows. The list commands support --query, --offset, --limit and --sort with name, price or price-asc. Use --table for Markdown. Use market-status to see missing data. Only market-refresh without --snapshot, explicit rates-refresh without --offline and eligible post-result refreshes request pricing data. Demo stays offline.

## Render and review the desktop

Generate a **fresh** set of measurements before rendering the complete desktop. The signed calculator test creates `upgrade-data.json` and `import-data.json` in the preview directory. The renderer refuses incomplete input. Use a synthetic home with a local catalog for the full price tables. The command renders in memory and writes PNG files only under the directory you select.

```powershell
$env:POB2_TEST_PACK = (Resolve-Path "$bin/baseline.pack").Path
$env:POB2_PREVIEW_DIR = Join-Path $PWD 'assistant/.local' ("preview-" + [guid]::NewGuid().ToString('N'))
$env:POB2_PREVIEW_CATALOG = $data
$env:POB2_CRAFT_PREVIEW = Join-Path $env:POB2_PREVIEW_DIR "crafting"
cargo test --manifest-path $manifest --locked --offline --release --test calculator -- --nocapture
if ($LASTEXITCODE) { throw 'Calculator validation failed' }
cargo test --manifest-path $manifest --locked --offline --release --lib -- desktop::preview desktop::crafting --nocapture --test-threads=1
if ($LASTEXITCODE) { throw 'Preview validation failed' }
Get-ChildItem -LiteralPath $env:POB2_PREVIEW_DIR -Filter '*.png'
Get-ChildItem -LiteralPath $env:POB2_CRAFT_PREVIEW -Filter '*.png'
Remove-Item Env:POB2_PREVIEW_DIR,Env:POB2_PREVIEW_CATALOG,Env:POB2_CRAFT_PREVIEW
```

Without a preview directory, the regular test suite still exercises navigation, focus, typed searches, table ownership, clipboard requests to an offscreen output, small windows and page-specific controls. The opt-in run adds the full set of visuals. The packaged account test uses an independent synthetic account transport and the extracted program for its private worker. See [Windows delivery](DELIVERY.md#clean-install-and-upgrade-tests).
