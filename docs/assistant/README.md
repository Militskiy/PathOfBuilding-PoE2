# PoE2 Optimizer development plan

**PoE2 Optimizer is the Rust interface for [our existing fork](https://github.com/Militskiy/PathOfBuilding-PoE2) of [Path of Building 2 Community](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2).** This branch builds a local Windows x64 package. It retains the fork's history, build files, Lua calculation and import modules and upstream update path. [Build, verify and recover the installation](DELIVERY.md). Live authorization and public distribution have separate prerequisites.

Choose a league to check drops. Save the ones you want to compare. For a first offline comparison use **Upgrade Check → Add character → Preview offline sample**. When linked, **Sync character** refreshes a supported saved build in one action. The eight screens use a subset of the fork's capabilities. The original tree editor, gem planner and full calculation views remain available for future work in the repository.

See the [implementation log](PROGRESS.md), [capability inventory](PARITY.md) and [build notes](BUILD.md). The milestones below are acceptance criteria. The log distinguishes completed checks from the historical experiments.

## Where to start

- [Development workflow](DEVELOPMENT.md) covers `main`, feature worktrees, verification and upstream sync.
- [Windows package](DELIVERY.md) covers the six files, keyboard controls, updates, rollback and clean-install checks.
- [Features and parity](FEATURES.md) defines the visible UI, the behavior to carry over and the commands that stay outside navigation.
- [Engine and updates](ENGINE.md) covers Rust, LuaJIT, upstream changes, compatibility, benchmarks and rollback.
- [GGG integration](GGG.md) covers sign-in, character selection, sync, exchange data and what each source can prove.
- [Market setup](MARKET.md) explains offline samples, coverage, public sources and the optional economy relay.
- [Planning commands](PLANNING.md) covers character analysis, stash review, gear, trade, crafting and progression.
- [Migration and recovery](MIGRATION.md) covers opt-in imports into a separate data home.
- [Crafting](CRAFTING.md) covers the league-only equipment planner, examples and evidence.
- [Verification](VERIFICATION.md) defines the fixtures, data migration, performance checks and Windows release tests.

## Structure

The Rust workspace under `assistant/` contains the desktop, command entry points, services, data storage and engine adapter. The product-specific Lua code lives in `assistant/engine/`. The upstream layout and generated sources are unchanged.

The UI sends a typed request to an application service. The service validates the league, character, revision and input, then runs the work off the UI thread. One typed result carries stable IDs, values, units, links, warnings and provenance. Render the interactive table, Markdown and JSON from this result. The UI never parses display text to recover prices or identities. Use the same services for command-line access, deterministic tests and future screens.

Choose the least disruptive implementation for each feature after inspecting the working reference. Rust owns the installed application. Legacy Python is a development reference for behavior and tests. V1 must run on a clean Windows machine without Python, Git, an installed PoB, an external overlay or an AI session.

## Milestones

Work in order. Review each diff, run the matching [checks](VERIFICATION.md) and record results before starting the next step. Fix failures in code you changed. Keep service-dependent verification explicitly blocked when access is unavailable and continue the independent work.

| Step | Implement | Evidence to record |
| --- | --- | --- |
| 0. Baseline | Verify origin, upstream, branch and revisions. Inventory the reference UI, commands, schemas, fixtures, attribution and licenses. Set up build instructions, ignored local storage and a progress log. | Clean clone identity, baseline results and a row for every existing capability with an owner and test. |
| 1. Engine | Make a minimal Rust host load a pinned headless PoB2 pack. Stage a second revision and switch safely. | Same host binary, two versions, correct swap and restore, rejected bad pack, separate timing measurements. |
| 2. First usable build | Rebuild the assistant shell and local storage. Deliver Quick Loot and Loot History with synthetic item batches, real parsing and the price evidence model. | One read, fast first result, private mode, duplicate and standout tests. A working offline build with no login. |
| 3. Character and gear | Add native GGG authorization, roster, full sync and Undo. Wire Upgrade Check to the actual Lua engine. | One selected character, one complete update, both ring slots, no lost sets and no partial writes. Record fixture and live outcomes separately. |
| 4. Market | Complete Unique Prices, Crafting Bases, Currency Exchange and Market Cache. Connect their data to Quick Loot and the Instant Buyout links. | Dynamic search, evidence, cross-currency ordering, stale handling, failed refresh and safe search tests. |
| 5. Remaining behavior | Port the analysis, planning, stash, purchases, crafting, upgrades, runes and progression commands. Complete migration and compatibility coverage. | Parity report lists every command as verified, intentionally superseded or blocked with a concrete reason. Data restoration tested on copies. |
| 6. Delivery | Finish the combined update control, accessibility and performance review. Build the Windows package and test it outside the checkout. | Clean first run, update and recovery, sanitized file inventory, checksums, timings and repeatable build instructions. |

## Development records

Create `docs/assistant/PROGRESS.md` and a small parity table with columns for capability, reference evidence, implementation, test, status and remaining gap. Add build and test commands after actually running them. For each milestone record the date, exact revisions, files changed, decisions and reasons, pass/fail/skip counts, timings, remaining risks and next step. Use synthetic examples. Protect secrets and local paths in public documentation.

Keep a scoped agent guide concise. Point to these documents by task. Follow upstream conventions in `src/`, preserve contribution rules, distinguish fork downloads from upstream releases and retain the GGG non-affiliation notice. Update the main README as real functionality lands.

## After parity

Later work can expose the tree, item editor, gem links, configuration and calculation breakdowns one feature at a time. Reuse the saved build and engine services. Agree on each new screen and its tests first. V1 has no placeholder tabs for that backlog.
