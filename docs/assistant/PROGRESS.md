# Implementation log

## 2026-12-25 · M0 · Baseline

- Fork `Militskiy/PathOfBuilding-PoE2` at `c14083d742bdd069946ae201381389bbcf9848dd`. Its parent is upstream dev `cce19dded62c037ef570ebbcb7080dc18adb83cb`, checked with ls-remote. Local branch `assistant/native-desktop` from origin/dev. A clean sparse checkout at the same fork tip permits development during the full history download.
- Verified release references `fe64d19f40608af7595d4a737441c7651aa33e2f` (0.27.0) and `e149e23ace8f0af29a50b385d0703c28b3b74701` (0.28.0). No changes to upstream Lua or generated data. Read the upstream instructions, glossary, architecture, licence and closest import, comparison and equipment cases.
- Added the roadmap and feature, verification, engine and GGG guides to docs/assistant, linked from the fork README. Added the capability matrix, build notes, scoped instructions and ignore rules. The original interface contains seven pages. Preserve the reference's original eclipse, crest, font fallback and charcoal/gold theme. Replace Markdown parsing at the UI boundary with typed results.
- Used a disposable source allowlist, isolated homes and five reference test modules (character import, quick loot, exchange, market speed, loadout). Python 3.12.1, 81 cases in 7.743 s, 71 passed, 0 failed, 10 optional Lua tests skipped. No original project writes, account traffic or clipboard access. The old working directory had 116 status entries. The reference result applies only to that copy.
- Eight synthetic Practice blades, saved local asks, offline, record, Markdown table, 25 trials on a Windows x64 AMD family 26 host with 16 logical processors. Reference cold process median 229.397 ms, p95 238.994 ms. Warm CLI call median 25.622 ms, p95 32.533 ms. Includes database and formatting, excludes restoring the seed. Repeat in M2.
- Rust and Cargo 1.100.0 GNU, Git 2.33.1.windows.1, MinGW-w64 and Docker Compose 2.23.3. Git diff check passed at checkout. Docker daemon pipe absent, so Busted could not start. Use the actual headless sources in the Windows worker as an additional independent check.
- [GGG guidelines](https://www.pathofexile.com/developer/docs) still report new registrations paused. No product registration supplied. Keep live sign-in unavailable and verify via synthetic responses. [Economy guidance](https://poe.ninja/docs/api) recommends a caching proxy for desktop clients. No direct end-user fan-out.
- Next gate is the embedded calculator and safe pack switching. Package only allowlisted source inputs and their notices. The setup prompt, reference map and feasibility lab stay out of distribution.

### M0 review

**Standards** — One finding. Clarified root-relative native test commands to match upstream guidance. Ignore tests cover private settings, databases, keys and build output.

**Spec** — Two findings. Split shortcuts and their intended tests in the inventory and recorded the isolated baseline invocation and timing procedure. Confirm the full clone again at integration.

## 2026-12-25 · M1 · Native engine

- The initial full transfer failed with an HTTP/2 stream cancellation. Git removed the incomplete folder. Retried from the verified origin over HTTP/1.1 using blob filtering, then disabled sparse checkout. Confirmed 10,455 ancestors including the original fork tip, a non-shallow clone and all 2,388 current paths materialized after M0. Older blobs can be retrieved on demand. The local milestone branch advances by reviewed fast-forward only. Upstream is read-only. Source and licence files for both release tags matched Git tree object identities after CRLF normalization (1,288 and 1,299 respectively).
- New files in assistant include Cargo.toml, Cargo.lock, src/pack.rs, src/build.rs, src/engine/, engine/host.lua, engine/bridge.lua, scripts/New-EnginePack.ps1, examples/pack.rs, synthetic fixtures and engine tests. The Rust host embeds mlua 0.12.3 with LuaJIT 2.1.1794386141. The source loader replaces disk and socket access with a verified memory map. No licensed upstream data or generated scripts were modified. The bridge adapts the supplied assistant's reimport and calculation logic. The pack omits the upstream account and updater modules. [Build and test commands](BUILD.md) use MinGW-w64 and MSYS make.
- M1 uses the M0 source pins, bridge schema 1 and tree 1_0. The fork pack SHA-256 with this disposable trust key is `01a5e9a3bdd4672bff7467b85545ea61bcadfb05f4679849475a64e6969bf33d`. Three consecutive cached builds reused 1,293 files and reproduced all 6,930,218 bytes. Median assembly and signing 536.35 ms on the M0 machine, separate from readback. Local files only. No download time was measured.
- Early checks caught a missing manifest write and an attempt to start the original updater. Addressed both. Repeated calculations failed at batch 19 under the 1 GiB limit because upstream desktop garbage collection was delayed until 400%. With an earlier collection threshold and a high-water check the same limit held through 50 batches of three real calculations. An unsupported XML revision reproduced stale output before the compatibility guard. The worker now rejects bad builds and discards a failed Lua state.
- Seven standard Rust cases passed. One opt-in stress case was run separately with a signed dev pack and passed in 25.08 s. Format, all-target check, Clippy with warnings denied and staged whitespace checks passed. Docker remained unavailable. No shared Lua changes were needed.

### M1 review

**Standards** — Four findings and one simplification. Verify imported equipment identities, read the current tree declaration from GameVersions and cross-check at runtime, distinguish missing modules from syntax failures, and attach typed validation data. Removed the redundant planning flag.

**Spec** — Five findings. Reject unsupported and malformed XML without poisoning the next request. Exercise a Windows share lock on the actual atomic commit and reopen the saved selection. Validate the first import and reimport with a shared inactive item, Unicode set title and configuration. Stamp measurements with calculator source, pack digest, bridge and build revision. The broader account and equipment matrix belongs to M3.

### Three end-to-end trials

Unchanged x64 host SHA-256 `232c041ec72eba313ee7c8ce3530a04ad776cbe6727349cf5bb01592a0d6d0a0`. The two release packs returned 71 → 101 → 71 life, 0.47984375 Blade of Night DPS on the unchanged Ranger and a separately imported level 47 Spark character. The dev baseline passed the same control and reload checks. No external runtime on PATH.

| Pack | Verification ms | In-memory extraction ms | Cold Lua init ms | First batch ms | Warm batch ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| 0.27.0 | 6.65 | 75.05 | 1685.11 | 372.50 | 425.32 |
| 0.28.0 | 6.44 | 76.43 | 1660.45 | 375.72 | 449.50 |

All figures are local medians. A batch contains three calculations. Warm values are medians of seven batches per trial. Installation staged in 188.96 ms, validated in 3785.23 ms and committed in 3.15 ms. Recovery validated in 3461.00 ms and committed in 3.65 ms. The old worker ran 10, 10, 10 batches during installation in the three trials. Each trial rejected malformed, wrongly signed, altered and intentionally broken packs, rejected an interrupted activation, reopened the previous valid selection, rolled back and preserved the original XML. Next gate is the offline league-only desktop and loot history.

## 2026-12-25 · M2 · Offline drops

Based on M1 `4b95f26af0ebad8e8f3269921ccae3b4279a0d22`. Implemented the egui shell, Windows history reader, direct Rust CLI, item parser, rules, trade filters, evidence, tables, history and versioned SQLite storage under assistant. Existing PoB2 code remains unchanged. Reused the reference's original artwork and the 36 item rule sets. Bundled the Exiled Exchange 2 attribution alongside the filter adapter. No external overlay or listing requests. Windows history is available only through the requested input mode. No live clipboard, sign-in or browser actions were tested.

### Standards

Seven findings, including advisory improvements. Require a credible item before keeping history and reject the synthetic email-shaped noise. Preserve drop and price provenance separately. Use the actual leader identity in chat, surface companion report errors and reject a malformed bare HTTPS prefix without a panic. Cache table order and use shared price expiry constants. Highest risk was unrelated history reaching storage.

### Spec

Seven findings. Preserve stacks in immediate summaries and keep them out of saved reports. Reprice the in-memory batch with its original identities and notes. Respect the recorded direction for cost reports. Keep desktop search queues separate from all available links. Grade jewels with their own limits. Carry the original owner and ID across replay and clear cached views when changing owner. Highest risk was substituting a same-text character drop for the explicitly selected league copy. Added regression tests.

### Validation

The age rules have two distinct effects. A direct, consistent sample loses medium confidence after 15 minutes. A protected item can still be flagged as an older ballpark leader for less than 24 hours, with a recheck warning. A base-only sample never values rare rolls. View prices in original units and compare full-precision equivalents when available.

The Rust formatting gate, all-target check, Clippy with warnings denied and offline workspace tests passed. 24 passed, 0 failed, 1 opt-in engine endurance case previously passed in M1. Three optimized desktop checks passed with image output enabled. Reviewed startup, Quick Loot at 1280 × 828 and 900 × 660, Loot History and the ask editor. Fixed clipped age and missing glyphs, centered the editor and confirmed keyboard text filtering and late-reply rejection.

Nine release CLI smoke scenarios passed on a minimal System32 PATH with a fresh home and no pack. The offline benchmark (same machine and fixture as M0, 25 trials per mode) measures through the complete Markdown table, process creation and capture included for cold runs. Seed restoration is excluded. It ran under restricted networking, with no price transport on this path. Rust cold median 98.867 ms, p95 100.410 ms. Warm median 8.535 ms, p95 9.413 ms. A separate 11-run smoke probe took about 93 ms for the version command alone. Release host SHA-256 `105da5c7b88f90ab3e56243d7726cdb14740b2fede6bede60819a9d08ba672ee`. Next gate is native consent, complete sync, Undo and real gear calculations.
