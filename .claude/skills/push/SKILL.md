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
| `workspace/**`, `deno.json`, `.github/**` | `env -u NODE_OPTIONS deno task check`, `env -u NODE_OPTIONS deno task runtime`, `env -u NODE_OPTIONS deno task test` |

A new component adds its row here and its job to `.github/workflows/checks.yml` in the same commit.

## Related tests

`env -u NODE_OPTIONS deno task test`

## Record-only gate

For a commit that changes only `tasks/`: `./scripts/findings.py check` and `git diff --check`.

## Push

An ordinary push, never forced. Then wait for the `Checks` workflow of the pushed commit on Windows, macOS
and Linux: `gh run watch <id> --exit-status`. The work is finished when all three are green. A red run is
repaired as part of the same task.

There is no deployment and no release yet.
