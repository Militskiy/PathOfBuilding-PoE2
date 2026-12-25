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

## Engine builds and tests

Use Rust 1.100.0 and Cargo.lock. On the GNU toolchain put the MinGW-w64 bin directory first and MSYS make on PATH. Use a fresh, private key directory outside the repository. The following generates local development trust. It does not publish or install a release. Keep the same key directory for compatible pack rebuilds. The player executable receives only the public verification key.

```powershell
$env:PATH = "C:\msys64\mingw64\bin;C:\msys64\usr\bin;$env:PATH"
$manifest = 'assistant/Cargo.toml'
$keys = Join-Path $env:LOCALAPPDATA 'PoE2AssistantDevelopmentKeys'
$env:CARGO_TARGET_DIR = Join-Path $PWD 'assistant/target'
if (!(Test-Path -LiteralPath $keys)) {
    cargo run --manifest-path $manifest --release --locked --example pack -- keygen $keys
}
$env:POB2_ENGINE_PUBLIC_KEY = (Get-Content -Raw -LiteralPath "$keys/public.hex").Trim()
$bin = Join-Path $env:CARGO_TARGET_DIR release
./assistant/scripts/New-EnginePack.ps1 -KeyDirectory $keys -Output "$bin/baseline.pack"
cargo build --manifest-path $manifest --locked --release
& "$bin/pob2-optimizer.exe" --self-test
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
& "$bin/pob2-optimizer.exe" --engine-audit "$bin/0.27.0.pack" "$bin/0.28.0.pack" "$bin/broken.pack"
```

Use a dedicated development key for these tests. Never ship tests, the pack builder, the deliberately broken candidate or the key directory. Without a trusted public key an ordinary Cargo build can still run independent functionality. Engine operations fail closed.
