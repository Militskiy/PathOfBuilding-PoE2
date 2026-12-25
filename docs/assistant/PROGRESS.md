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
