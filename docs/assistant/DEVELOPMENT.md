# Developing PoE2 Optimizer

Use the `PoE2-optimizer` Git root on `main` for integration. The private workspace and its dormant copy are for recovery. Keep `dev`, `assistant/native-desktop` and tags intact. The `origin` remote points to [Militskiy/PoE2-Optimizer](https://github.com/Militskiy/PoE2-Optimizer). [Path of Building 2 Community](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2) is the read-only `upstream`.

Read [AGENTS.md](../../AGENTS.md), the [Windows instructions](../../assistant/AGENTS.md), the [plan](README.md), [capabilities and gaps](PARITY.md) and [recent checks](PROGRESS.md). The [remaining interface work](README.md#after-parity) is tracked with the plan.

## One task per worktree

Run these commands in PowerShell from the clean primary checkout. Choose a unique short task name. Check the root, branch, status and worktrees before creating anything.

```powershell
git rev-parse --show-toplevel
git status --short --branch
git worktree list
$task = 'loot-filter'
$work = Join-Path $env:LOCALAPPDATA "PoE2-Optimizer-Worktrees\$task"
git worktree add -b "feature/$task" $work main
if ($LASTEXITCODE) { throw 'Choose an unused path and branch' }
```

Open that worktree as the project's folder in a separate Codex chat. Start at its root. Give each task a distinct scope and coordinate changes to shared files such as Cargo.lock. Keep build outputs isolated and use a disposable profile for every test.

```powershell
$env:CARGO_TARGET_DIR = Join-Path $PWD 'assistant\target'
$data = Join-Path $env:TEMP ([guid]::NewGuid().ToString('N'))
$manifest = 'assistant/Cargo.toml'
cargo fmt --manifest-path $manifest --all --check
cargo check --manifest-path $manifest --locked --all-targets
cargo test --manifest-path $manifest --locked --workspace
cargo clippy --manifest-path $manifest --locked --all-targets -- -D warnings
git diff --check
git status --short --branch
```

Use the GNU toolchain and signed calculator steps in [BUILD](BUILD.md). Pass `--home $data` to the app and supply fixture files. Run the [verification gates](VERIFICATION.md) for the changes, including [clean extraction and rollback](DELIVERY.md#clean-install-and-upgrade-tests) for delivery changes. Run `docker compose run --rm busted-tests` for shared Lua changes. Use [the isolated alternative](BUILD.md#baseline-checks) when Docker is unavailable.

On GitHub, pushes and pull requests targeting `main` run the Lua checks. Changes under `assistant/` also run the Windows checks. Signing and portable tests stay local. The upstream spell checker retains its `dev` triggers and manual dispatch. The scheduled beta job on `main` is restricted to the upstream repository.

Review the diff and untracked files. Commit only the intended changes. If `main` advanced, integrate it in the task worktree and retest. From the clean primary checkout, review `git diff main...feature/$task` and use `git merge --ff-only "feature/$task"` for the tested result. Close tools using the task worktree, check that it is merged and clean, and preserve any unique ignored files before `git worktree remove $work`. Never force removal.

## Sync upstream

From the primary checkout, verify the upstream identity and fetch only the reviewed branch with `git fetch --no-tags upstream refs/heads/dev:refs/remotes/upstream/dev`. Inspect `git log --left-right --oneline main...upstream/dev`. Use a separate sync worktree from `main`, then run `git merge --no-ff --no-commit upstream/dev` there. Review conflicts, generated inputs, licenses, workflows and the [calculator pins](ENGINE.md#building-the-next-pack) before committing. Test the merged tree and verify the signed pack against its intended source revision. Integrate the tested commit on `main` with a fast-forward.

Ask before any push or GitHub change. Never rewrite shared history or publish a local test package. The human contributor alone reviews and submits any upstream pull request against `dev` under [CONTRIBUTING.md](../../CONTRIBUTING.md).
