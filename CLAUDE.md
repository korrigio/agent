# Korrigio Agent: project context

A free, open-source desktop app in which teachers plan lessons with an AI agent. Public repository
`korrigio/agent`, default branch `main`.

Read [docs/CONCEPT.md](docs/CONCEPT.md) before any work. It holds the product decisions. The plan for
the current step is in [docs/plans/](docs/plans/).

## Layout

| Path | What lives there |
| --- | --- |
| `docs/` | concept and plans |
| `workspace/` | the closed workspace: runs the agent's Python code in Deno and Pyodide |
| `tasks/` | findings, decisions and build ledger |
| `scripts/findings.py` | vendored from agent-kit; refresh only with `kit sync .` |

## Rules of the product

- A new lesson starts with its goal and concept, not with files. Having no material is the normal case.
- The agent gets wide access. Add a limit only for a concrete reason of safety or law.
- One current file per document. The agent continues in the file the teacher edited and never saves a
  second copy beside it. Every change can be undone.
- No scanning or warning about pupils' names or schoolbook pages. That is the teacher's responsibility.
- ChatGPT and Gemini are the only AI services.
- The interface is German and must be understood without technical knowledge.

## Rules of the code

- The agent's code runs only through `workspace/start.mjs` or an exact equivalent in the app. Its
  permissions are the security boundary: never add one to make something work. Fetching, rendering and
  saving are done by the app outside the workspace.
- What comes back from the workspace is untrusted, including file names and sizes.
- `workspace/runtime-lock.json` pins every file of the Python runtime with its hash.
- Code copied from ChessRiddle Studio (GPL-3.0) or Hermes (MIT) keeps its copyright and licence notice.
  Changed GPL-3.0 files carry a dated note.
- Everything here is public. Never commit pupils' data, schoolbook content, other people's teaching
  material, names of private persons or credentials.

## Commands

Deno 2.9.10 is required. On Felix's machine run them without `NODE_OPTIONS`, whose preload Deno refuses:

```bash
env -u NODE_OPTIONS deno task runtime
env -u NODE_OPTIONS deno task check
env -u NODE_OPTIONS deno task test
```

## Workflow

Complete changes through `.claude/skills/push/SKILL.md`: review of the staged diff before every commit,
then checks and push. `tasks/findings.md` is the work queue. New checks are added only when a real
mistake shows that they are needed.
