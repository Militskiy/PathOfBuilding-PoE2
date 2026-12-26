# Developing PoE2 Optimizer

Use the `PoE2-optimizer` Git root on `main` for integration. The private workspace and its dormant copy are for recovery. Keep `dev`, `assistant/native-desktop` and tags intact. The `origin` remote points to [Militskiy/PoE2-Optimizer](https://github.com/Militskiy/PoE2-Optimizer). [Path of Building 2 Community](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2) is the read-only `upstream`.

Read [AGENTS.md](../../AGENTS.md), the [Windows instructions](../../assistant/AGENTS.md), the [plan](README.md), [capabilities and gaps](PARITY.md) and [recent checks](PROGRESS.md). The [remaining interface work](README.md#after-parity) is tracked with the plan.

## One task per worktree

Create each feature worktree under the primary checkout's ignored `.worktrees/` directory. Run these commands in PowerShell from the clean, tested `main` checkout. Choose a unique short folder name. If the location is unavailable, report the problem before choosing another location.

```powershell
$root = git rev-parse --show-toplevel
if ($LASTEXITCODE -ne 0 -or (git branch --show-current) -ne 'main') { throw 'Start in the primary main checkout' }
git status --short --branch
git worktree list
$task = 'loot-filter'
$work = Join-Path $root ".worktrees\$task"
git -C $root check-ignore -q -- ".worktrees/$task/"
if ($LASTEXITCODE -ne 0) { throw 'Check the root .gitignore rule for /.worktrees/' }
git worktree add -b "feature/$task" $work main
if ($LASTEXITCODE) { throw 'Choose an unused path and branch' }
Set-Location -LiteralPath $work
```

For a separate Codex chat, open the existing `.worktrees/<task>` folder directly. Create other worktrees from the primary checkout to avoid nesting them. Coordinate changes to shared files such as Cargo.lock.

## Development files

Run the checks from the task checkout. Keep builds in `assistant/target/`, test profiles and previews in `assistant/.local/`, reports in `assistant/reports/` and packages in `assistant/dist/`. Git ignores these folders. Copy any results you need to keep into the corresponding folder in the primary checkout before retiring a worktree.

Keep signing keys, credentials and recovery backups outside the checkout. Use the existing player data location for normal play. The [clean installation tests](DELIVERY.md#clean-install-and-upgrade-tests) use an isolated temporary directory outside the checkout.

```powershell
$env:CARGO_TARGET_DIR = Join-Path $PWD 'assistant\target'
$data = Join-Path $PWD 'assistant/.local' ([guid]::NewGuid().ToString('N'))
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

## Review and integration

1. Review the diff and untracked files. Commit only the intended changes. Report the worktree path, branch, tested commit and checks. Leave the branch and worktree available for review. A request to implement or test a feature does not authorize changing `main`.
2. With explicit user approval to integrate, return to the clean primary checkout (`Set-Location -LiteralPath $root` in the same shell). Review `git diff main...feature/$task` and fast-forward with `git merge --ff-only "feature/$task"`. If the branches diverged, resolve that in the task worktree and retest before integration. Ask separately before pushing or changing GitHub.
3. After integration, remove the task worktree unless the user wants it kept. From the primary checkout, confirm its registered path and branch with `git worktree list`, verify `git merge-base --is-ancestor "feature/$task" main` succeeds and inspect `git -C $work status --short --untracked-files=all --ignored`. Only run `git worktree remove $work` when the worktree is idle, clean and free of unique ignored files. Keep the branch. If in doubt, leave the checkout in place and explain why. Never force removal.

## Sync upstream

From the primary checkout, verify the upstream identity and fetch only the reviewed branch with `git fetch --no-tags upstream refs/heads/dev:refs/remotes/upstream/dev`. Inspect `git log --left-right --oneline main...upstream/dev`. Use a separate sync worktree under `.worktrees/` from `main`, then run `git merge --no-ff --no-commit upstream/dev` there. Review conflicts, generated inputs, licenses, workflows and the [calculator pins](ENGINE.md#building-the-next-pack) before committing. Test the merged tree and verify the signed pack against its intended source revision. Follow [review and integration](#review-and-integration) for approval and cleanup.

Ask before any push or GitHub change. Never rewrite shared history or publish a local test package. The human contributor alone reviews and submits any upstream pull request against `dev` under [CONTRIBUTING.md](../../CONTRIBUTING.md).
