# Building PoE2 Assistant

Use Windows x64, Rust 1.100.0 for the x86_64-pc-windows-gnu host, MinGW-w64 GCC and windres. Set the toolchain directory on the build shell's PATH. Use a short build directory for Cargo on Windows. The desktop and its private calculator worker will share an executable.

The [upstream instructions](../../CONTRIBUTING.md) cover the original PoB2 build and Lua tests. Run checks from the repository root. Select the native workspace with `--manifest-path assistant/Cargo.toml`. Keep all test data synthetic.

## Baseline checks

```powershell
git status --short --branch
git remote -v
git rev-parse HEAD
git diff --check
docker compose run --rm busted-tests
```

The Docker command requires a running daemon. See [verification](VERIFICATION.md) for the corresponding embedded checks and [progress](PROGRESS.md) for actual results. Do not start another desktop or download player data to run tests.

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
