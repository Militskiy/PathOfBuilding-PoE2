# Updating the PoB2 fork's Lua engine

The Rust interface and PoB2 Lua sources live in one repository. The Windows executable uses a separately signed pack for compatible updates to formulas, items and passive trees.

## What changes on update

| Change | Work required |
| --- | --- |
| Lua formulas, item data or passive trees with compatible interfaces | Build and test a new engine pack. The Rust executable stays unchanged. |
| Lua module layout or import fields change | Adapt the Lua bridge, bump its interface version when needed and test old saves. A bridge preserving the existing contract can ship with the pack. |
| Incompatible bridge protocol, LuaJIT binary, native module or host change | Ship a tested application update containing a compatible pack. Retain the previous working pair for recovery. |
| League prices or price observations | Refresh the independent market cache. Keep the calculator and build revisions unchanged. |

## Rust host

Rust owns account tokens, networking, SQLite, UI state and the update verifier. The Windows application uses [mlua](https://docs.rs/mlua/latest/mlua/) with the [LuaJIT and vendored features](https://github.com/mlua-rs/mlua#feature-flags). Cargo.lock pins the dependencies. The [delivery guide](DELIVERY.md) describes the toolchain, licenses, release inventory and recovery procedure.

A private worker mode of the same installed executable hosts LuaJIT directly. It runs with a restricted environment, no visible window and a single owner per Lua state. Replacing the worker leaves the UI's working directory unchanged. No Lua object crosses a process or revision boundary.

Quick Loot can render without starting Lua. Warm an engine on demand for character work. Batch related comparisons, reuse initialized immutable data, and create a clean build for each independent request. Bound input sizes, time and memory. Return structured errors. Discard results for an obsolete league, character, snapshot, skill, weapon set, request or engine revision.

## Narrow bridge

Inspect `src/HeadlessWrapper.lua`, `src/Modules/Build.lua`, `src/Modules/Calcs.lua` and `src/Classes/ImportTab.lua` at the actual checkout. Preserve the headless bootstrap, including PoB's custom script headers, runtime Lua modules and initialization frames. Test UTF-8 names, packaged paths, multiple sets, runes and unusual equipment. The upstream JSON helper can leave the main skill and configuration unset. Verify both explicitly.

Expose a small versioned interface. Suggested operations are engine information, import from a validated character, load a snapshot, calculate, compare a batch and serialize a disposable build. Pass typed values or bounded records across the boundary. Never assemble source from item strings, XML or account responses. No OAuth secrets, unrestricted network requests or UI automation in the bridge.

A result carries the engine revision, bridge version, build revision, selected skill and weapon set, measured stats, unmet requirements and warnings. Represent a missing stat separately from zero. Keep the original snapshot unchanged through simulations. Compare an unchanged build before and after each batch to catch state leakage. Reproduce the original import adapter's preservation of inactive sets and compatible skill choices. Remove compatibility fixes once the new upstream data and regression cases prove they are redundant.

## Building the next pack

1. **Keep the fork current.** Use a reviewed upstream release tag and verified commit for a candidate. Record the fork commit, upstream base and adapter revision separately. Reconcile upstream changes in a development branch. Preserve fork patches and local work. No Git operation is required on a player's PC.
2. **Package the runtime inputs.** Trace the actual dependency graph. Start with headless Lua under `src/`, `Classes/`, `Data/`, `Modules/`, `TreeData/`, the required `runtime/lua/` modules, adapter and notices. Inventory any missing dependencies. Package Lua source and data in a deterministic order. Exclude player files, credentials, developer settings and desktop binaries. Avoid embedding every changing Lua file with Rust `include_bytes!`. Ship an offline baseline pack beside the host.
3. **Make incremental builds cheap.** Hash normalized paths and contents. Reuse unchanged file blobs, cached dependencies and CI outputs. Skip the native build for compatible pack-only changes. Test that changing only a Lua input alters the pack digest and leaves the application hash fixed. Publish nothing while developing locally.
4. **Describe compatibility.** Include a manifest with version, platform, source pins, supported host and runtime versions, bridge schema, tree/data revisions, sizes and SHA-256 digests. Lua is executable code. Authenticate published manifests with a trusted release key or equivalent verified release channel using a maintained library. Keep signing keys outside the repository. Development fixtures use separate disposable trust.
5. **Stage safely.** Download only from the configured release source into a new directory. Check authenticity and compatibility before running candidate code. Enforce size bounds and a file allowlist. Reject path traversal, absolute paths, links, duplicate paths and Windows filename collisions. Hash extracted files and verify reused copies. Never load arbitrary scripts from user profiles.
6. **Test while the old engine runs.** Start a fresh candidate state. Run the synthetic baseline, repeated baseline, gear swap, full character import, XML round trip and a second unrelated character. Check expected changes for the new version. A legitimate balance change needs a documented explanation. A failed, incompatible or interrupted update keeps the old selection.
7. **Activate once.** Atomically replace one small selection file on the same volume after verification. Bind new jobs to the new revision. Let existing jobs finish on their original state or cancel them. Invalidate comparison caches, preserve user builds and keep a known-good previous version. Verify recovery after a crash. Never mutate the live Lua state module by module.

One **Check for updates** control reports the installed revision and proposed compatible update. An explicit install verifies and activates it. **Recovery** contains the previous verified version. Incompatible packs should identify the required host update. The original PoB updater must never update this fork in place.

## Feasibility evidence

On Windows x64, one optimized Rust executable loaded LuaJIT 2.1, the reference Lua bridge and locally staged PoB2 0.27.0 and 0.28.0 sources. Five fresh runs gave these medians.

| Operation | Median |
| --- | ---: |
| Initialize 0.27.0 and run three checks | 1,818.9 ms |
| Initialize 0.28.0 and run three checks | 1,816.7 ms |
| Select the prepared 0.28.0 state and run three more checks | 242.9 ms |
| Three warm calculations, median of per-run medians | 200.5 ms |
| Restore the previous state and run three checks | 257.4 ms |

Each trial used an unchanged host binary. A synthetic Blade of Night build returned 71 life, 101 after a +30 life change and 71 after restoration. A deliberately broken adapter failed while the active state remained usable. These timings cover local execution with unpacked files and the OS cache available. They exclude build, signing, transfer, extraction and production update integration. Version selection in this experiment was in memory. Re-run the end-to-end checks on the actual product before promising an update time.

A separate five-run packaging benchmark used the existing development tooling. Rebuilding the 0.28.0 pack from 1,299 local files took a median 1,239.7 ms and reproduced the same 7,116,159-byte archive each time. Verifying and extracting it took 1,077.2 ms. A second full read and verification of the extracted tree took 2,343.0 ms. Players can receive the prebuilt archive. Measure verification independently and keep it off the interactive path.

## Implemented protocol 1

The Rust host uses [mlua](https://docs.rs/mlua/latest/mlua/) with vendored LuaJIT. The executable starts itself with a private worker mode, restricted environment and length-prefixed pipe messages. The worker opens the signed archive once, owns a single Lua state and binds results to source, adapter schema, pack hash and input revision. A failed operation discards the state. Later operations on the same worker must reopen the same verified digest. The Lua heap is capped at 1 GiB. Reading a worker response has a 60-second timeout.

The source adapter is part of each signed pack. The filesystem and network restrictions are in the host. A source change preserving this protocol requires a new signed pack. A change to the host loader or verification key requires a new executable. The headless wrapper, PoB entry point, data tables, XML handling and import functions remain upstream inputs. The compatibility shim supplies a missing Incursion arm only if its ID and base are both absent.

Local activation stages a content-addressed file under the data home, validates that exact content in a fresh worker, and durably writes a small selection with an atomic same-directory rename. A per-install file lock excludes overlapping installs. The old worker continues on its pinned revision. The application stores player builds separately. See [the build guide](BUILD.md) for reproduction. The release key, production distribution and live services are separate from synthetic verification.

## Host and calculator releases

The [portable installer](DELIVERY.md#update-or-recover) lives in the same executable. `engine` accepts its home either after the action or via the global `--home` option. `updates check` accepts a signed calculator file, a calculator-only release directory or a full native release directory. The receipt binds the proposed bytes or signed inventory to the running host and the current and target calculator choices. If a previously installed target retains an independent calculator, the proposal identifies its effective revision. The installer holds the host lock and rechecks both selections before activation. A changed or missing bundled pack is rejected on first use, even if signed as a valid standalone calculator. The desktop discards an edited path or expired proposal. The CLI repeats verification on install.

For a signed local calculator directory, copy a reviewed pack to `baseline.pack` in a fresh directory, then run the release signer with the **separate** release key. The player executable needs only the public keys. A standalone `.pack` needs only its embedded calculator signature. The following assumes the [development key setup](DELIVERY.md#reproduce-the-local-build) and the [two tagged packs](BUILD.md#engine-builds-and-tests).

```powershell
$feed = Join-Path $PWD 'assistant/.local' ("feed-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $feed | Out-Null
Copy-Item -LiteralPath "$bin\0.27.0.pack" -Destination "$feed\baseline.pack"
cargo run --manifest-path $manifest --locked --offline --release --example release -- $feed engine $releases
& $app --home $data updates check --source $feed
```

A production maintainer can bind one fixed HTTPS directory at compile time via `POB2_RELEASE_ORIGIN`. The client accepts only the expected filenames and refuses redirects. The local packaging script deliberately clears this variable. No public URL, delivery time or production signature is implied. The program and pack verification keys must be different. The application executable, a native module or a new trust anchor requires a reviewed native update.
