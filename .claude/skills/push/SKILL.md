---
name: push
description: Review the staged diff before commit, check, commit and push authorized Korrigio Agent changes to its public GitHub repository. Use at task completion, for an explicit push request, or when build invokes the project push workflow.
---

# Push Korrigio Agent

Read `CLAUDE.md`, `~/.claude/references/push-review-policy.md` and
`~/.claude/references/review-lens-contract.md` first. They own authorization, review, triage and failure
handling. This file adds only what is specific to this project.

Order: review the staged diff and run the checks, commit, fetch and rebase, run the checks on the clean
tree, push, wait for GitHub.

## Destination

`origin` is `korrigio/agent` on github.com, branch `main` tracking `origin/main`. The repository is
**public**. Before each push, read the upload range for pupils' data, schoolbook content, other people's
material, private names, private paths and credentials.

## Review before commit

Select the lenses under the shared policy. `review-correctness` and `review-root-cause` always apply.

Sensitive paths: `workspace/**`, `.github/workflows/**`, and any code that writes to the teacher's
folders, handles sign-in or stores secrets.

## Checks

| Changed | Command from the repository root |
| --- | --- |
| everything | `git diff --check`, `./scripts/findings.py check`, `env -u KIT_ROOT kit sync --check .` |
| everything below | `pnpm install --frozen-lockfile`, `env -u NODE_OPTIONS pnpm exec deno task runtime` |
| `workspace/**`, `src/**`, `deno.json`, `package.json`, `pnpm-lock.yaml`, `.github/**` | `env -u NODE_OPTIONS pnpm exec deno task check` |
| `workspace/**`, `deno.json`, `package.json`, `pnpm-lock.yaml`, `.github/**` | `env -u NODE_OPTIONS pnpm exec deno task test` |
| `src/**`, `index.html`, `vite.config.ts`, `tsconfig.json`, `package.json`, `pnpm-lock.yaml`, `.github/**` | `pnpm typecheck`, `pnpm test`, `pnpm build` |
| `src-tauri/**`, `workspace/**`, `src/bindings.ts`, `package.json`, `pnpm-lock.yaml`, `.github/**` | after `pnpm build`, in `src-tauri/`: `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked` |
| `src-tauri/**`, `workspace/**`, `package.json`, `pnpm-lock.yaml`, `.github/**` | `pnpm tauri build` |

A new component adds its row here and its job to `.github/workflows/checks.yml` in the same commit.

## Related tests

`env -u NODE_OPTIONS pnpm exec deno task test`, `pnpm test`, and `cargo test --locked` in `src-tauri/`

## Record-only gate

For a commit that changes only `tasks/`: `./scripts/findings.py check` and `git diff --check`.

## Push

An ordinary push, never forced. Then wait for the `Checks` workflow of the pushed commit on Windows, macOS
and Linux: `gh run watch <id> --exit-status`. The work is finished when both jobs are green on all three. A red run is
repaired as part of the same task.

There is no deployment and no release yet.
