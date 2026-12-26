# Windows package and recovery

PoE2 Optimizer 0.1.5 is a **private Windows x64 development build** of [the PoE2 Optimizer fork](https://github.com/Militskiy/PoE2-Optimizer). This product isn't affiliated with or endorsed by Grinding Gear Games in any way.

## First upgrade from PoE2 Assistant

1. Close the old app without signing out. Back up the entire data home while all instances are closed. Keep the old installation, including its executable, signed inventory and `.versions` directory if present.
2. Verify `PoE2-Optimizer-0.1.5-windows-x64.zip` against the trusted build record. Extract all six files together into a **fresh** writable folder. The old launcher checks the exact name `pob2-optimizer.exe` in its signed inventory. Do not feed it the renamed package, rename either binary or mix installation folders.
3. Start `poe2-optimizer.exe` with the same Windows account and the same `--home` if you used one. Check your saved league, builds, history and preferences. The default database stays at `%LOCALAPPDATA%\PoB2-optimizer\v1\optimizer.sqlite3`. A saved grant keeps its original [Windows credential target](GGG.md#desktop-sign-in-and-preview-in-011). No legacy database import is needed.
4. Verify the bundled calculator with the commands below. If a separate calculator was signed with a different development key, it cannot be trusted by this build. Keep the old profile backup and use a build with compatible trust for normal upgrades. A test-signed ZIP is for isolated profiles only.

To go back after this first switch, close the new app and reopen the intact old installation. Restoring an older profile backup would also revert newer edits. Keep those edits before restoring any data. Subsequent updates and rollback between compatible **PoE2 Optimizer** builds use [the normal recovery controls](#update-or-recover).

## Start here

1. Obtain the ZIP and SHA256SUMS.txt from the same trusted local build. Compare the ZIP hash against the build record. Windows Authenticode and a public update service are outside this build.
2. Extract into a new writable directory. Keep the six files together. Double-click `poe2-optimizer.exe`. No separate game, PoB, Git, Python, Lua, overlay or service is required. The Windows application uses the system graphics driver, fonts and TLS stack.
3. Pick a league before checking drops. Quick Loot initially shows saved items. Leave **Sync last character on launch** off for offline startup. To try it without a clipboard or network, choose **Item file** and **Local prices only**. Use **Private** to avoid saving an item. Click a name for details or its price to open an Instant Buyout search. A search link says nothing about stock.
4. For a synthetic comparison set the league to **Practice**, save the example ring from the [fixtures](../../assistant/fixtures) and use **Account → Preview offline sample**. Save the preview and compare the ring. Check both legal ring positions. The import identifies the effect PoB2 cannot measure on Maligaro's Perfection.
5. The separate [account guide](GGG.md) explains native browser consent and session lifetime. **Sync character** updates a linked, supported build. Give consent only on the official site. The desktop remembers the login in Windows Credential Manager for the current Windows user and application profile. Sign out from **Account** to remove it. In Account, turn on **Sync last character on launch** to refresh the selected linked character automatically the next time you open the app. If 0.1.0 was your last sign-in, authorize once in this build. If you already see **Sign-in saved for this Windows user** in 0.1.1 or later, close that app without signing out. Open 0.1.5 with the same Windows account and data home. A valid grant can renew there. An expired or revoked grant needs fresh consent. Choose **Snapshot details** or the review button in Account to inspect the full time, affected equipment slots and level warnings without making a comparison. The release checks used synthetic accounts exclusively.
6. Read [market setup](MARKET.md) for catalog installation, reviewed prices and optional provider coverage. [Planning](PLANNING.md) and [migration](MIGRATION.md) document commands outside the nine desktop pages. A real migration requires a separate decision and a verified backup.
7. Open [Crafting](CRAFTING.md) with **Alt+8**. The built-in catalog and examples work on a clean machine. Review the current league, quote age and material costs. Rehearse on a copy or track your own inputs. The session ends on closing the app or changing leagues. Export a report to keep a record.

Alt+1 through Alt+7 keep the original page bindings. Alt+8 opens Crafting and Alt+9 opens Account. Use Ctrl+F for filtering, Page Up and Page Down to change pages, Tab or Shift+Tab for focus, Space to select a drop, Enter to activate a focused control, Alt+U for updates and Escape to dismiss a dialog. Open details for the full text of truncated values. Use **Copy row and details** for an explicit clipboard write. Synthetic tests inspect the offscreen request only. AccessKit labels, focus and scaling have automated coverage. A human screen-reader session has not been run.

### Inventory

| File | Purpose |
| --- | --- |
| poe2-optimizer.exe | Rust desktop and CLI, SQLite, LuaJIT and isolated calculator worker |
| baseline.pack | Signed Lua sources, data, adapter and upstream license for offline use |
| release.p2 | Signed inventory of the other five files, platform and engine identity |
| README.txt | Starter instructions and limitations |
| LICENSE.md | License and bundled upstream attribution |
| THIRD-PARTY.txt | Rust, LuaJIT, native toolchain, font and dependency notices |

There are two independent Ed25519 verification keys. The calculator key can authorize Lua packs only. The release key authorizes a native executable with its complete inventory, including the separately authenticated calculator. The initial local ZIP must come from a trusted source. A checksum supplied with an untrusted executable cannot establish trust. The maintainer harness uses separate public keys before launching the extracted copy.

## Update or recover

Use **Check for updates**. Supply the path of a compatible signed `.pack` or an extracted signed release directory. With no path this build checks for `updates/release.p2` beside the original application. No network origin is configured. Review the proposed revision and size. **Install** rechecks the proposal, file contents and compatibility. A change to the path clears the desktop proposal. After 15 minutes check again. Prefer the exact `--expected` receipt for `updates install` or `engine update`. The legacy `engine update --version VERSION --commit COMMIT` form selects a source revision only. A receipt also binds the adapter, signed contents and selection.

A calculator update takes effect after a fresh worker verifies the baseline, swap, restore, full import and XML reload. Jobs remain bound to the digest they opened. Stale results cannot replace a saved snapshot after the calculator changes. **Recovery** can restore the previous calculator or the one beside the active executable.

A native update stages a full directory under `.versions` beside the original executable. The proposal identifies the effective calculator, including any healthy independent selection retained for that application. Installation locks the current application and both relevant calculator selections, tests the candidate’s bundle and checks any retained calculator. A damaged target selector is identified as a bundle repair before installing. It then replaces `.versions/current.json` atomically. Close and start the **original** executable again. The launcher checks the selected program and forwards the command. Keep the original program, pack and notices available for recovery. A broken launcher selection or damaged selected executable opens the original with a recovery warning.

Program selection is per extracted installation. The chosen **data home** is separate and defaults to `%LOCALAPPDATA%\PoB2-optimizer`. It holds versioned player data under `v1` and per-host calculator selections under `engines`. Rollback restores a previously checked pair without undoing player edits. Use **Undo** on the character for the prior snapshot. If the original files are damaged, extract a fresh verified ZIP elsewhere. Close all instances before backing up the entire data home. Keep the old installation until its replacement has passed verification.

Run the following inside an extracted directory in PowerShell. Use a fresh home and a signed alternate pack supplied separately. The plain self-test uses the executable and pack in the current folder. The updates verification follows the active selection.

```powershell
$app = Join-Path $PWD 'poe2-optimizer.exe'
$data = Join-Path $env:TEMP ([guid]::NewGuid().ToString('N'))
& $app --self-test
& $app --home $data updates verify
& $app --home $data updates status
# Set $media to a trusted alternate .pack or signed directory first.
$check = & $app --home $data updates check --source $media | ConvertFrom-Json
$check.proposal
# Review the result before the next command.
if ($check.proposal) {
    & $app --home $data updates install --source $media --expected $check.proposal.receipt
}
& $app --home $data updates verify
```

For calculator rollback use `engine rollback`, or `engine recover` to validate and select the bundled calculator. For an application rollback use `updates restore --expected ID`, taking ID from `previous_application.id` in `updates status`. Use `updates recover` for the original application. This explicit recovery retains its selected calculator if it passes the checks and restores its signed bundle otherwise. Supply the same `--home` throughout and run verification again. A candidate that fails verification leaves the previous selection in place.

## Reproduce the local build

Use the repository root in 64-bit PowerShell 7.3 or later on Windows. The tested host uses Rust 1.100.0 **x86_64-pc-windows-gnu**, MinGW-w64 GCC, windres, objdump, MSYS make and the licensing files of that toolchain. Use a short local build path. The current Git source tree for the pinned fork revision must be present. See [building and tests](BUILD.md) for pack-only builds and the standalone test suite.

Only the maintainer needs keys. Use two new directories outside all repositories, build caches and output folders. Preserve them privately for compatible local updates. Generating new keys makes a different trust domain. Never distribute a key directory.

```powershell
$ErrorActionPreference = 'Stop'
$env:PATH = "C:\msys64\mingw64\bin;C:\msys64\usr\bin;$env:PATH"
$manifest = 'assistant/Cargo.toml'
$env:CARGO_TARGET_DIR = Join-Path $PWD 'assistant/target'
$bin = Join-Path $env:CARGO_TARGET_DIR 'release'
$keys = Join-Path $env:LOCALAPPDATA 'PoE2OptimizerDevelopmentKeys'
$releases = Join-Path $env:LOCALAPPDATA 'PoE2OptimizerReleaseDevelopmentKeys'
cargo fetch --manifest-path $manifest --locked --target x86_64-pc-windows-gnu
foreach ($keyDir in $keys,$releases) {
    if (!(Test-Path -LiteralPath $keyDir)) {
        cargo run --manifest-path $manifest --locked --release --example pack -- keygen $keyDir
        if ($LASTEXITCODE) { throw 'Development key creation failed' }
    }
}
$env:POB2_ENGINE_PUBLIC_KEY = [IO.File]::ReadAllText("$keys\public.hex").Trim()
$env:POB2_RELEASE_PUBLIC_KEY = [IO.File]::ReadAllText("$releases\public.hex").Trim()
$out = Join-Path $PWD ("assistant/dist/" + [guid]::NewGuid().ToString('N'))
./assistant/scripts/New-Portable.ps1 -KeyDirectory $keys -ReleaseKeyDirectory $releases -OutputDirectory $out -Offline
Get-Content "$out\SHA256SUMS.txt"
```

After the first dependency fetch, builds can run offline. The script uses a separate Cargo target directory for remapped paths, disables the PE timestamp and fixes ZIP timestamps. It validates source pins when building a pack. Use `-Baseline` only for an already reviewed and signed calculator. It checks imports, licenses, signatures, size bounds, key material, local paths and the actual staged calculator. Repeatable steps do not imply identical native bytes across machines or toolchains.

### Clean-install and upgrade tests

The 0.1.5 check includes the original seven page bindings, Crafting on Alt+8, Account on Alt+9, a priced boots proof, an optional synthetic character comparison and a seeded two-model Greatsword rehearsal. Use the same two independent test keys for both renamed builds. The harness verifies the application and both calculator states after switching, recovery, rollback and reinstallation.

Use an unused extraction path outside the checkout. The harness authenticates the extracted files, creates fresh temporary homes and launches a second copy with a restricted environment. The build toolchain stays in the test parent. The optional **-Window** check launches and closes only its own windows on a private Windows desktop in the interactive session. It never switches desktops. This reproduces a clean application directory and environment on the test PC, without claiming a fresh OS image.

```powershell
$test = @{
    Archive = "$out\PoE2-Optimizer-0.1.5-windows-x64.zip"
    EnginePublicKey = "$keys\public.hex"
    ReleasePublicKey = "$releases\public.hex"
    ExtractTo = Join-Path $env:TEMP ([guid]::NewGuid().ToString('N'))
}
./assistant/scripts/Test-Portable.ps1 @test -Window
```

For the full update trial first make the 0.27.0 and 0.28.0 packs in the [engine instructions](BUILD.md#engine-builds-and-tests) with these same keys. The following builds a disposable 0.1.6 fixture from **committed** 0.1.5 sources and the checkout’s original license. Select only the assistant tree so Git does not request unrelated blobs from a partial clone. It changes only the exported copy and lets Cargo update its lockfile. Both packages remain private test materials.

```powershell
$scratch = Join-Path $env:TEMP ("p2-candidate-" + [guid]::NewGuid().ToString('N'))
$source = Join-Path $scratch 'source'
$candidate = Join-Path $scratch 'candidate'
New-Item -ItemType Directory -Path $scratch | Out-Null
git archive --format=zip --prefix=assistant/ --output "$scratch\source.zip" HEAD:assistant
if ($LASTEXITCODE) { throw 'Cannot export committed sources' }
Expand-Archive -LiteralPath "$scratch\source.zip" -DestinationPath $source
Copy-Item -LiteralPath LICENSE.md -Destination $source
$toml = Join-Path $source 'assistant\Cargo.toml'
$text = [IO.File]::ReadAllText($toml)
if (!$text.Contains('version = "0.1.5"')) { throw 'Choose the next application version' }
[IO.File]::WriteAllText($toml, $text.Replace('version = "0.1.5"','version = "0.1.6"'))
Push-Location -LiteralPath $source
try {
    cargo metadata --manifest-path assistant/Cargo.toml --offline --format-version 1 --filter-platform x86_64-pc-windows-gnu | Out-Null
    if ($LASTEXITCODE) { throw 'Cannot update the test copy of Cargo.lock' }
    $build = @{
        KeyDirectory = $keys
        ReleaseKeyDirectory = $releases
        Baseline = "$bin\0.28.0.pack"
        OutputDirectory = "$scratch\out"
        TargetDirectory = "$scratch\build"
        Offline = $true
    }
    ./assistant/scripts/New-Portable.ps1 @build
    Expand-Archive -LiteralPath "$scratch\out\PoE2-Optimizer-0.1.6-windows-x64.zip" -DestinationPath $candidate
} finally {
    Pop-Location
}
$test.ExtractTo = Join-Path $scratch 'original'
$test.AlternatePack = "$bin\0.27.0.pack"
$test.CandidateDirectory = $candidate
./assistant/scripts/Test-Portable.ps1 @test -Window
```

The optional checks exercise changed and damaged files, interrupted selection, rollback, restore, reinstallation, stale proposals, account sync and restart with the original database intact. See [the validation log](PROGRESS.md) for counts, machine, measurements and exclusions. Nothing here pushes a branch, starts sign-in, publishes a feed or authorizes a public release.
