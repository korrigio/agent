# Build ledger

One line per build run. `plan_adopted_per_round` counts the lens findings adopted as Fix in each round of
plan review.

| Date | Task | Phases | Model/effort per phase | Duration per phase | Fix rounds | Plan findings | plan_adopted_per_round | Final findings | Gates | Note |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-12-23 | App window and basic structure (f-20261223-01) | 1 | orchestrator (Opus 5.6), lenses agy sensitive | about 30 min | 2 | 10 | r1=10 r2=0 | 10 adopted, 1 skipped | push gate green on b61a34b; CI run 51333419511 green on Linux and Windows, macOS not proven (no machine free, two attempts cancelled) | diff_adopted_per_round r1=10 r2=0 r3=0; about 50 min of waiting for macOS machines; one test-only change after r2: the environment is no longer printed on failure |
| 2026-12-23 | File service with history and undo (f-20261223-02) | 1 | orchestrator (Opus 5.6), lenses agy sensitive, plan lens review-plan | not measured separately | 5 | 14 | r1=12 r2=0 | 23 adopted, 0 skipped | push gate green on 87b56dd, bb1f0bd, f7cba9f; CI run 51358983999 green on all three systems after two red Windows runs | diff_adopted_per_round r1=18 r2=3 r3=2 r4=0 r5=0 r6=0 r7=0; r5 to r7 close repairs after Windows CI: an unused import, the teacher's newest text only in the history, slow tests; taking back was repaired three times and then judged as a mechanism without findings |
| 2026-12-23 | Connect ChatGPT and Gemini (f-20261223-03) | 1 | orchestrator (Opus 5.6), lenses agy sensitive and normal, plan lens review-plan | not measured separately | 3 | 14 | r1=14 r2=0 | 27 adopted, 2 skipped | push gate green on f998cea; CI run 51369660075 green on all three systems in the first attempt | diff_adopted_per_round r1=16 r2=7 r3=4 r4=0; r2 includes two weak tests found by mutation; skipped: shared CSS rules, a last readability nit in a test; the free plan of Gemini went to Felix as f-20261223-11 |
