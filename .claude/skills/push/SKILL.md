---
name: push
description: Review the staged diff before commit, check, commit and push authorized Korrigio Agent changes to its public GitHub repository. Use at task completion, for an explicit push request, or when build invokes the project push workflow.
---

# Push Korrigio Agent

Read `CLAUDE.md`, `~/.claude/references/push-review-policy.md` and
`~/.claude/references/review-lens-contract.md` first. They own authorization, review, triage and failure
handling. This file adds only what is specific to this project.

Order: review the staged diff and run the checks, commit, fetch and rebase, run the checks on the clean
tree, push, install on this computer, wait for GitHub.

## Destination

`origin` is `korrigio/agent` on github.com, branch `main` tracking `origin/main`. The repository is
**public**. Before each push, read the upload range for pupils' data, schoolbook content, other people's
material, private names, private paths and credentials.

## Review before commit

Select the lenses under the shared policy. `review-correctness` and `review-root-cause` always apply.

Sensitive paths: `workspace/**`, `converter/**`, `speech/**`, `src-tauri/src/pages/**`, `src-tauri/src/speech/**`, `.github/workflows/**`, and any code that writes to the teacher's
folders, handles sign-in or stores secrets.

## Checks

| Changed | Command from the repository root |
| --- | --- |
| everything | `git diff --check`, `./scripts/findings.py check`, `env -u KIT_ROOT kit sync --check .` |
| everything below | `pnpm install --frozen-lockfile`, `env -u NODE_OPTIONS pnpm exec deno task runtime`, `env -u NODE_OPTIONS pnpm exec deno task converter`, `env -u NODE_OPTIONS pnpm exec deno task speech` |
| `workspace/**`, `converter/**`, `speech/**`, `notices/**`, `src/**`, `deno.json`, `package.json`, `pnpm-lock.yaml`, `.github/**` | `env -u NODE_OPTIONS pnpm exec deno task check` |
| `workspace/**`, `converter/**`, `speech/**`, `notices/**`, `LICENSE`, `src-tauri/Cargo.lock`, `src-tauri/Cargo.toml`, `src-tauri/rust-toolchain.toml`, `deno.json`, `package.json`, `pnpm-lock.yaml`, `.github/**` | `env -u NODE_OPTIONS pnpm exec deno task test` |
| `src/**`, `index.html`, `vite.config.ts`, `tsconfig.json`, `package.json`, `pnpm-lock.yaml`, `.github/**` | `pnpm typecheck`, `pnpm test`, `pnpm build` |
| `src-tauri/**`, `workspace/**`, `converter/**`, `speech/**`, `src/bindings.ts`, `package.json`, `pnpm-lock.yaml`, `.github/**` | after `pnpm build`, in `src-tauri/`: `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`, where LibreOffice is installed also `cargo test --locked --test pages -- --ignored` |
| `src-tauri/src/speech/**`, `src-tauri/tests/speech.rs`, `speech/**` | in `src-tauri/`: `cargo test --locked --test speech -- --ignored` (loads 790 MB once) |
| `src-tauri/src/snapshot.rs`, `src-tauri/tests/snapshot.rs` | in `src-tauri/`: `cargo test --locked --test snapshot -- --ignored` (opens a window for a moment) |
| `src-tauri/**`, `workspace/**`, `converter/**`, `speech/**`, `notices/**`, `package.json`, `pnpm-lock.yaml`, `.github/**` | `pnpm tauri build` |

A new component adds its row here and its job to `.github/workflows/checks.yml` in the same commit.

## Related tests

`env -u NODE_OPTIONS pnpm exec deno task test`, `pnpm test`, and `cargo test --locked` in `src-tauri/`

## Record-only gate

For a commit that changes only `tasks/`: `./scripts/findings.py check` and `git diff --check`.

## Push

An ordinary push, never forced. Then wait for the `Checks` workflow of the pushed commit on Windows, macOS
and Linux: `gh run watch <id> --exit-status`. The work is finished when both jobs are green on all three. A red run is
repaired as part of the same task.

**No macOS machine.** GitHub sometimes has no free macOS machine and cancels the job after about 15 minutes
with the annotation "The job was not acquired by Runner of type hosted". Such a job is no result, neither red
nor green, also for the shared policy's check for red jobs before a push. When all Windows and Linux jobs are
green and only macOS jobs were cancelled this way:

1. If the run has had only one attempt, run `gh run rerun <id> --failed` once and wait again.
2. If a second or later attempt was cancelled the same way, stop waiting. The push is finished. The closing
   note names the run and says "macOS not proven"; it claims nothing for macOS. The finding may be closed,
   even if its proof names all three systems.
3. Every push tests macOS again. Before starting work, look at the newest macOS result on `main`: a job that
   did not succeed for any other reason, including its own time limit, is repaired first.
4. Only the last open finding needs macOS: close it in its own commit, after both macOS jobs are green on the
   newest code commit of `main`. If step 2 applies instead, set it to `Blocked: waits-for-macos`, push that
   and end the session. A later session may rerun that run once with `gh run rerun <id> --failed`, regardless
   of earlier attempts, and closes the finding when both macOS jobs are green.

A push that changes only `tasks/` does not wait for `Checks`.

## Install on Felix's computer

After every push that changes a file in the rows for `pnpm build` or `pnpm tauri build` above, or `deno.json`, but not `.github/**`, run
`scripts/install-local.sh` from a clean checkout that is exactly `origin/main`, right after the push and
without waiting for `Checks`, and tell Felix which commit is installed and that it is there at the next start of the app. When
another session has pushed meanwhile, update the checkout first. A failed build is repaired like a red run.

A release is a step of its own and needs Felix's word: `docs/RELEASE.md`. Felix, 2026-12-28: "you install the new version for me to
test it every time you fix something and only release a new one when I tell you to".
