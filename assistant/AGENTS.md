# PoE2 Optimizer for Windows

Follow the [fork workflow](../docs/assistant/DEVELOPMENT.md) from `main`. Use a private test home per worktree. The binary is `poe2-optimizer.exe` and the library is `pob2_optimizer`. Preserve the existing profile path, SQLite identity, migration IDs and Windows credential lookup. See [first upgrade and recovery](../docs/assistant/DELIVERY.md#first-upgrade-from-poe2-assistant).

Read the root AGENTS.md and CONTRIBUTING.md. Start with [the plan](../docs/assistant/README.md) and the [current log](../docs/assistant/PROGRESS.md). Use FEATURES for behavior, ENGINE for calculator work, GGG for account and provider boundaries, and VERIFICATION for the gates.

Keep upstream and generated inputs intact. Use typed Rust results for the UI, Markdown and JSON. Keep Quick Loot independent of Lua and sign-in. Test with synthetic homes and supplied input. Never use a real clipboard, player directory, external PoB installation or borrowed registration in development. Never fetch equipment listings. Only verified Instant Buyout links may open on a player action.

Follow [build instructions](../docs/assistant/BUILD.md). Verify the affected boundary, review the diff including new files, and update the progress and parity records. Keep keys, local paths and generated packages out of Git.
