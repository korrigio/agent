# Findings

Work queue under `~/.claude/references/findings-ledger-contract.md`. `./scripts/findings.py check` validates
it and `drain-findings.sh` works through it.

**Area vocabulary:** `app`, `files`, `ai`, `render`, `workspace`, `agent`, `lessons`, `workflow`

`app` is the window and structure, `files` the file service, `ai` the AI connections, `render` page images,
`workspace` the closed workspace, `agent` the agent loop and its tools, `lessons` the teaching instructions,
`workflow` everything else.

---

## 2026-12-23 — filed through the inbox spool

### 2026-12-23 — Build the app window and its basic structure
* **ID:** f-20261223-01 · **Status:** open · **Area:** app · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** there is no app yet, only the closed workspace in `workspace/`. Read `docs/CONCEPT.md` and `docs/plans/step-1-agent-and-workspace.md` first; they are the specification. This is step 1 of 7 and everything else builds on it.
* **Where:** new `src-tauri/` and `src/`; `workspace/start.mjs` is the reference for starting the workspace.
* **Goal:** (1) a Tauri 2 app with a React and TypeScript window: choose a folder, a plain chat area, a list of files; German texts. (2) Typed commands between Rust and the window. (3) Deno and the Python runtime are supplied with the app, and Rust starts the workspace with exactly the permissions of `workspace/start.mjs`, the memory limit, a time limit and a limit on the size of its output. (4) Builds and tests on Windows, macOS and Linux in `.github/workflows/checks.yml`; the rows for the new commands are added to the push skill.
* **Not part of it:** AI, saving into folders, classes, memory, calendar, signing, release.
* **Proof:** a test in Rust runs Python through the supplied runtime and repeats the refused attempts of `workspace/isolation.test.mjs`, on all three systems; a built app starts the workspace on a computer without Deno installed; a screenshot of the window.
* **Open question:** which parts of ChessRiddle Studio's structure (`~/Projekte/chessfable`: typed bindings, build workflow, single door to native functions) are worth taking over, without its chess code and its large set of checks?
* **Found by:** plan for step 1, agreed with Felix on 2026-12-23
* **Impact class:** behaviour
