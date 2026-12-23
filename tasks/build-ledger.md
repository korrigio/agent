# Build ledger

One line per build run. `plan_adopted_per_round` counts the lens findings adopted as Fix in each round of
plan review.

| Date | Task | Phases | Model/effort per phase | Duration per phase | Fix rounds | Plan findings | plan_adopted_per_round | Final findings | Gates | Note |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-12-23 | App window and basic structure (f-20261223-01) | 1 | orchestrator (Opus 5.6), lenses agy sensitive | about 30 min | 2 | 10 | r1=10 r2=0 | 10 adopted, 1 skipped | push gate green on b61a34b; CI run 51333419511 green on Linux and Windows, macOS not proven (no machine free, two attempts cancelled) | diff_adopted_per_round r1=10 r2=0 r3=0; about 50 min of waiting for macOS machines; one test-only change after r2: the environment is no longer printed on failure |
