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
* **ID:** f-20261223-01 · **Status:** handled · **Area:** app · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** there is no app yet, only the closed workspace in `workspace/`. Read `docs/CONCEPT.md` and `docs/plans/step-1-agent-and-workspace.md` first; they are the specification. Every other entry builds on this one.
* **Where:** new `src-tauri/` and `src/`; `workspace/start.mjs` is the reference for starting the workspace.
* **Goal:** (1) a Tauri 2 app with a React and TypeScript window: choose a folder, a plain chat area, a list of files; German texts. (2) Typed commands between Rust and the window. (3) Deno and the Python runtime are supplied with the app, and Rust starts the workspace with exactly the permissions of `workspace/start.mjs`, the memory limit, a time limit and a limit on the size of its output. (4) Builds and tests on Windows, macOS and Linux in `.github/workflows/checks.yml`; the rows for the new commands are added to the push skill.
* **Not part of it:** AI, saving into folders, classes, memory, calendar, signing, release.
* **Proof:** a test in Rust runs Python through the supplied runtime and repeats the refused attempts of `workspace/isolation.test.mjs`, on all three systems; a built app starts the workspace on a computer without Deno installed; a screenshot of the window.
* **Open question:** which parts of ChessRiddle Studio's structure (`~/Projekte/chessfable`: typed bindings, build workflow, single door to native functions) are worth taking over, without its chess code and its large set of checks?
* **Found by:** plan for step 1, agreed with Felix on 2026-12-23
* **Impact class:** behaviour
* **Done (2026-12-23, b61a34b):** Tauri 2 app with a German React window (choose a folder, files grouped by subfolder, the place for the chat, which is disabled until an AI is connected), typed commands with generated `src/bindings.ts`, Deno and the Python runtime supplied with the app, `Workspace::run` in Rust with the shared arguments, a time limit (60 s) and an output limit (512 MiB). Checks on three systems in `checks.yml`, rows in the push skill.
* **Proof:** `src-tauri/tests/workspace.rs` repeats every attempt from `workspace/attempts.mjs`; with wider permissions it reports 11 of them. In run 51333419511 all Linux and Windows jobs are green: the installed package starts its workspace without Deno there, on Linux also in a local container without network. Screenshots of the real window were looked at.
* **Open question answered:** d-20261223-01.
* **Rejected:** logging the discarded causes of folder errors: the app has no log yet.
* **macOS not proven:** in run 51333419511 GitHub cancelled both macOS jobs in two attempts, because no macOS machine was free; a third attempt was still queued at closing. Neither the tests nor the build of the app have run on macOS. The earlier run 51311593481 proves only the workspace tests from before this change there. Every later push tries macOS again, and a job that runs and fails is repaired first.
<!-- ledger-meta {"command":"close","effect_lines":5,"effect_sha256":"b4d430ae5b4586bd57f932a9dd54755a7b93ffe82725cfcf7f1f477f1ce62929","header_sha256":"3cf816e182b575ae00d6f24115ee568f57eab31e537913a15bbf97ed91cc0fd0","header_status":"handled","input_sha256":"3a6388af5d19c316b523518bdb43046f232d7b2f3bb13c29e1b6f5812b8a0208","kind":"mutation-receipt","operation":"3405927318a7f39c153019c799155d03085b7edb5debc3cbcb9c6c2598940e94","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-01"],"target":"f-20261223-01","v":1} -->

---

## 2026-12-23 — filed through the inbox spool

### 2026-12-23 — Build the file service with history and undo
* **ID:** f-20261223-02 · **Status:** handled · **Area:** files · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** nothing can read or save files in the teacher's folders yet. Read `docs/CONCEPT.md` and `docs/plans/step-1-agent-and-workspace.md` first; they are the specification. The section "File service" lists the eight rules it must keep.
* **Where:** Rust code of the app, the only part that touches the teacher's folders, and `src/` for the window.
* **Depends on:** f-20261223-01. If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step` and pick nothing in its place.
* **Goal:** list and search the allowed folders without copying them; hand opened files to the workspace; save all files of one answer together; one current file per document; history with "created", "edited by the agent" and "edited outside the app"; restore any version; undo a whole answer. The window shows the files with their history and offers restoring, undoing and opening. A file that changed or is open in Office or LibreOffice is never overwritten, and no second copy is saved. File names that come back from the workspace are untrusted.
* **Proof:** automated tests on all three systems for: a change during the work, a file open in another program, two files of which one is open or changed, edits saved while finished work waits, undo after a later edit, links that lead out of the folder, new names that already exist, and a crash at every point of saving. No teacher file is ever lost in any of them.
* **Open question:** how is a file replaced safely on each system when the app's data and the teacher's folder are on different drives, including OneDrive and Nextcloud folders?
* **Found by:** plan for step 1, agreed with Felix on 2026-12-23
* **Impact class:** behaviour
* **From f-20261223-01 (2026-12-23):** `choose_folder` in `src-tauri/src/folder.rs` opens the dialog and returns only names. The chosen folder is not remembered, neither in Rust nor across a restart, and the list is not renewed when files change; both belong here. Names in `workspace::File` that come out of the workspace are any text and unchecked.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"8f42cd225b6dbab3770eb82c824f3847f0c85afd1b52bc9a22aeb2c4d3aee38a","input_sha256":"9cbf171e82b011fa5f687e49fa9414465a4730d691c7f8516521ff2917b36bc5","kind":"mutation-receipt","operation":"7865a98a32230ee014072747da17538220af33b6baf235615b60a3b765c962c4","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-02"],"target":"f-20261223-02","v":1} -->

* **Done (2026-12-23, d964bef, bb1f0bd, f7cba9f):** the file service in `src-tauri/src/files/` lists, searches and opens the chosen folder, saves all files of an answer together or not at all, keeps every version, restores a version and undoes a whole answer. The window remembers the folder, renews the list when it gets the focus, opens files, and shows the history with restoring and undoing. Names from the workspace are checked.
* **Proof:** run 51358983999 is green with all six jobs on Windows, macOS and Linux. The tests end the app at every point of saving, undoing and restoring, and let the teacher save, replace or delete a file at every point. Breaking the safety checks one by one turned named tests red. The history, a refusal, restoring and undoing were looked at in the real window on Linux. The same run is the first proof on macOS for f-20261223-01.
* **Open question answered:** d-20261223-02. Not tested: real OneDrive and Nextcloud folders.
* **Known limits:** a program without a lock file that keeps a file open on Linux or macOS and writes into it later is not noticed. A file that the teacher renames is shown under its old name as no longer in the folder and starts a new history under the new one.
* **Rejected:** see d-20261223-02. Removing old versions is filed separately, because its period is a decision for Felix.
<!-- ledger-meta {"command":"close","effect_lines":5,"effect_sha256":"7729fe206093d2a748da8509f1db5cda92f64ba50aa05a2279d5872d8b652cd7","header_sha256":"848bc69875fbaee9fcf59f39f64dad7bc3a8fd3288667ea841904dbe639bf409","header_status":"handled","input_sha256":"8236625019db3f992a714583bdf54b0970968fcff5f2eef9c1ed83b17c518c9c","kind":"mutation-receipt","operation":"541c7487d46de58c93225208012e26fbaff6e676850b5b9033d2f7dae061bfcd","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-02"],"target":"f-20261223-02","v":1} -->

---

## 2026-12-23 — filed through the inbox spool

### 2026-12-23 — Connect ChatGPT and Gemini
* **ID:** f-20261223-03 · **Status:** handled · **Area:** ai · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** the app cannot talk to an AI yet. Read `docs/CONCEPT.md` and `docs/plans/step-1-agent-and-workspace.md` first; they are the specification.
* **Where:** Rust code of the app and `src/` for the window. Source: `~/Projekte/chessfable/src-tauri/src/coach/` (`chatgpt.rs`, `responses.rs`, `connections.rs`, `http.rs`, `sse.rs`, `backend.rs`) and `oauth_pkce.rs`, GPL-3.0.
* **Depends on:** f-20261223-01. If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step` and pick nothing in its place.
* **Goal:** sign in with ChatGPT and connect Gemini with an API key; secrets only in the system's key store and never in a log; one recommended model per service. Added compared with Studio: pictures in tool results, web search, long programs from the model. Gemini uses its own interface `generateContent`. The code is copied and separated from chess; a shared library comes later. The window has the sign-in, the field for the Gemini key, disconnecting and the one-time notice, which says that content and web searches go to the service. No Grok.
* **Proof:** tests against a simulated service for streaming, tool calls, pictures from tools, web search, a lost connection, a reached limit, cancelling and an expired sign-in. The current official documentation of both services is read before the formats are written. What only a real account can show is added to f-20261223-06 as an annotation, not claimed as proven.
* **Open question:** can Gemini combine web search with the app's own tools in one request, and if not, how does web search run as a separate request?
* **Found by:** plan for step 1, agreed with Felix on 2026-12-23
* **Impact class:** behaviour
* **Done (2026-12-23, 892b3d8):** `src-tauri/src/ai/` signs in with ChatGPT, checks and stores a Gemini key, and runs one streamed round with either service: text, tool calls, programs of several MiB, pictures in tool results, web search with its sources. Secrets are only in the system's key store. The window connects, signs in again after an expired sign-in, disconnects, and says once where the content goes.
* **Proof:** run 51369660075 is green with all six jobs on Windows, macOS and Linux. Simulated services over HTTP cover every point of the proof list, also two rounds at once with one refused token and a round cancelled during a refresh. Breaking ten safeguards one by one turned tests red; two gaps found that way were closed. The real key store is tested on Windows and macOS by every run, and was on KWallet by hand. The real services refused a wrong key and a wrong token as expected. The real window was looked at in its first state, seven other states in Chrome with simulated answers.
* **Open question answered:** yes, Gemini combines web search with the app's own tools in one request (preview for Gemini 3 and 4), see d-20261223-03.
* **Not proven:** everything that needs a real account; it is listed in f-20261223-06. Keys without billing are refused, although the concept offers the free plan: f-20261223-11.
* **Rejected:** see d-20261223-03.
<!-- ledger-meta {"command":"close","effect_lines":5,"effect_sha256":"81dc3ee875102a7bac2ee0221b1d3ea561a3cb7a25167ccc346a963f3e8a2a20","header_sha256":"35a2de63d7d7abff598616ce1bac7fbff824cb38d247feb0bf06b6d50a19f2d0","header_status":"handled","input_sha256":"dc5b299369395d5ad913593372f9af75c673770cf8318913d3b40b4d2f145ff6","kind":"mutation-receipt","operation":"4d2f0cbe1206751e12cac684d6d4d99efc71241c543e9e1900d2374800d09cef","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-03"],"target":"f-20261223-03","v":1} -->

---

## 2026-12-23 — filed through the inbox spool

### 2026-12-23 — Turn Office files and PDFs into page pictures
* **ID:** f-20261223-04 · **Status:** handled · **Area:** render · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** the agent cannot see pages yet, neither its own nor the teacher's. Text alone would miss most real material. Read `docs/CONCEPT.md` and `docs/plans/step-1-agent-and-workspace.md` first; they are the specification.
* **Where:** Rust code of the app, outside the closed workspace.
* **Depends on:** f-20261223-01. If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step` and pick nothing in its place.
* **Goal:** convert `.docx`, `.pptx`, `.ppsx`, `.odt`, `.doc`, `.ppt` to PDF with the ONLYOFFICE converter supplied with the app, and every PDF to pictures with the Rust library `hayro`. Free fonts replace missing Microsoft fonts, including Calibri Light. LibreOffice is the fallback if installed, and Microsoft Office on Windows may be used if installed. Files are untrusted: the converter runs as its own process with a time and memory limit.
* **Known from tests on Linux:** the converter `x2t` works from the command line with an XML task file that names `AllFonts.js` and a font folder; without them it fails with exit 80. Four files took under 3 seconds each. The converter folder has more than 370 MB unpacked, and one worksheet got an extra empty page.
* **Proof:** automated tests on all three systems with files made for the tests: each format, a scan, formulas, a missing font, a damaged file, and page counts compared with PDFs from Word. The size added to the app is measured and reported.
* **Open question:** which files of the converter are really needed, may they be supplied under the AGPL as a separate program, and how is its font list created on each system?
* **Found by:** plan for step 1, agreed with Felix on 2026-12-23
* **Impact class:** behaviour
* **Done (2026-12-23):** the app turns `.docx`, `.pptx`, `.ppsx`, `.odt`, `.doc`, `.ppt` and `.pdf` into JPEG pictures of single pages. The converter of ONLYOFFICE Document Builder 10.0.5 is prepared by `deno task converter` and supplied with the app; `src-tauri/src/pages/` starts it, LibreOffice as the second try, and the app itself a second time for drawing with `hayro`. For f-20261223-05: `Pages::new` with the app's program, the resource folder `converter` and `find_libre_office()`, then `look(document, pages)`; at most 20 pages at once, `incomplete` marks a page on which something could not be drawn.
* **Commits:** e8bf117, 2e2f1d0, 4de96f1. **Decision:** d-20261223-04.
* **Answer to the open question:** needed are `x2t`, all libraries it is linked with, the scripts for text and slides, all common scripts, fonts and dictionaries. They may be supplied as a separate program under the AGPL-3.0 with licence, notice and the place of the source (`converter/NOTICE.txt`). `x2t -create-allfonts` makes the list of fonts, the same way on every system.
* **Size:** unpacked 220 MB on Linux, 181 MB on Windows, 173 MB on macOS. Compressed about 90 MB of the 169 MB Linux package and about 55 MB of the 110 MB Windows installer.
* **Found on the way:** the converter fetched pictures that a document links to. A document made in the closed workspace could have sent data out this way. It is switched off, and a test with a web server fails without the switch.
* **Changes to d-20261223-04 after the first runs on macOS:** the complete `sdkjs/common` is supplied (11 MB more), and on macOS the programs get new signatures without an identity. The original ones are valid only for complete frameworks. When the app is signed before step 3 of the concept, these programs are signed with it.
* **Proof:** CI run 51401244678 is green on Linux and Windows, there also with the installed app. Tests: each format, a scan, formulas, missing fonts, damaged and locked files, links, time and memory limits, LibreOffice (Linux).
* **macOS not proven:** in run 51401244678 no machine was free, two attempts were cancelled. Two earlier runs had a machine and showed two real defects, first the signatures, then missing scripts. The first repair was seen to work on macOS, the second only on Linux with the scripts of macOS. The next push tests it; if the job `app (macos-latest)` is red there, that is repaired first.
* **Compared with Word:** not possible in CI. On the development computer 23 of 24 real Word files had as many pages as the PDF from Word beside them, one had 3 instead of 2. f-20261223-07 repeats this on the Windows computer.
* **Microsoft Office** is not used. It cannot be tested here.
<!-- ledger-meta {"command":"close","effect_lines":10,"effect_sha256":"e9e47a3432e3aedd0eb434cbe80d4607a2094647f3345259c65439e325bbcf74","header_sha256":"d390f846f66e8b49ef2b958fccc70817213d11db933866fd9c8702c5c6dca9f0","header_status":"handled","input_sha256":"14f58d8bd4bb6175784ed76f4e89658f095abaaf9fcb8146d50d241c2e3b4dee","kind":"mutation-receipt","operation":"c66d215978c15ccad3208bca0c92614833ea0f90b3e6178564a5dc58fcdcbbbb","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-04"],"target":"f-20261223-04","v":1} -->

---

## 2026-12-23 — filed through the inbox spool

### 2026-12-23 — Build the agent and its tools
* **ID:** f-20261223-05 · **Status:** handled · **Area:** agent · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** the parts exist separately, but no agent uses them. Read `docs/CONCEPT.md` and `docs/plans/step-1-agent-and-workspace.md` first; they are the specification.
* **Where:** Rust code of the app and the chat window. Models to learn from: the agent loop of Hermes (`~/.hermes/hermes-agent`, MIT) and its `skills/productivity/microsoft-office` scripts and instructions. The proprietary `powerpoint` skill must not be opened or used.
* **Depends on:** f-20261223-01 to f-20261223-04. If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step` and pick nothing in its place.
* **Goal:** the tools of the plan: list and search, read as text or pictures, run Python, look at pages, save, web search, fetch a picture with a free licence. A loop for long tasks: many rounds, retry after errors, shortening of long chats, stop, continue after a limit or a restart. The agent looks at every finished page and corrects it before it hands it over. It keeps working in the file the teacher edited. The Office scripts and the instructions for them are supplied in the workspace, which also gets subfolders if they need them.
* **Proof:** with a simulated AI service, complete runs that create, check, correct and save a presentation and a worksheet; a stop, a reached limit and a restart in the middle without lost work; a second request that builds on a change made in the file in between; a web page and a file with hidden instructions that cannot reach anything outside the allowed folders.
* **Open question:** how is a long chat shortened so that the goal, the decisions of the teacher and the state of the files are never lost?
* **Found by:** plan for step 1, agreed with Felix on 2026-12-23
* **Impact class:** behaviour
* **From f-20261223-01 (2026-12-23):** Rust starts the workspace with `Workspace::run` in `src-tauri/src/workspace.rs`; `supplied_workspace` in `lib.rs` finds the supplied parts. Dropping the call ends the program, which is how "stop" can work. Not covered yet, because nothing in the window starts it: when the app itself closes or crashes while code runs, the program must end as well. `kill_on_drop` does not run then, so endless code would keep a processor busy without a time limit.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"46ecf918d64e8e59afd477bd7eb2ca538efe87081b553b15fbefe2cd32e6da98","input_sha256":"625a229815239fe41170270393d5e88ec69335534293c20e11a89b94dee7842d","kind":"mutation-receipt","operation":"c914952c1f16aaafbaf9db31775ff7a992dd54b9905e317013c1c04f53f5b64e","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-05"],"target":"f-20261223-05","v":1} -->

* **From f-20261223-02 (2026-12-23):** the agent uses `Files` in `src-tauri/src/files/mod.rs`: `list`, `search`, `open_file` (gives a `workspace::File` and the version), `prepare(description, changes)` and `save(answer)`. The teacher reads the description in the history, so it is a short German sentence. After `Open` the same answer is saved again once the file is closed. After `Changed` the agent opens the file again, calls `discard` and prepares a new answer. After a restart a waiting answer still exists, but there is no list of waiting answers yet. The window reaches the service through `with_files` in `window.rs`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"955694b8b2c3ea876b33d050d8ffdf93801586b7fb582530095a59a47ea410dc","input_sha256":"cc72b86e3672419edfa70224279a400b88dc921fc80d04c5c45a3b0f427a41a5","kind":"mutation-receipt","operation":"bcd2bd67fe31b0274036bc475ceeaa034444132af3f81f2ef4e24774ed50fdb1","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-05"],"target":"f-20261223-05","v":1} -->

* **From f-20261223-03 (2026-12-23):** `ai::Ai::round` runs one round with either service. The caller keeps `Vec<Message>` (can be stored as JSON) and gives every tool call its `ToolResult`, also after a stop, because both services refuse a chat with an open call. It does not retry: `Unreachable`, `Overloaded` and `RateLimited` can pass, `LimitReached` lasts longer, after `SearchUnavailable` the same request works with `web_search: false`, and the teacher is told. Text of a failed round has already been shown but is not part of the chat. `Round.usage.input` tells how long a chat is.
* **Open here:** which service a chat uses when both are connected; a round cannot be sent to the other service. `Round.sources` have to be shown as links, and with Gemini `Round.search_suggestions` has to be shown unchanged with the text (Google's terms). It is HTML from outside, so it needs a frame without rights. The tests can use the simulated services in `src-tauri/src/ai/tests.rs`.
<!-- ledger-meta {"command":"annotate","effect_lines":2,"effect_sha256":"2f2c2a0c0a778f5c362f444118c0d915ba67d6effe0e8659e952c40bb9902056","input_sha256":"e367d7d443b26ede8f9280e2b7632690da4378338fae7e5e37b845632ad91b96","kind":"mutation-receipt","operation":"db11548284f0ad26e7177298683a20fca41951bc3dade72867ef8fe95068cb6e","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-05"],"target":"f-20261223-05","v":1} -->

* **Done (2026-12-23):** the agent works in the chat window with the tools of the plan: list and search, open and read, run Python, look at pages, save, find and fetch free pictures; the AI service searches the web. It is in `src-tauri/src/agent/`, the window in `src/Conversation.tsx` and `src/Items.tsx`, the scripts and instructions for Office files in `workspace/office/`.
* **Commits:** a5de43f, 35485c9, 9285638. **Decision:** d-20261223-05.
* **Answer to the open question:** the chat has two parts. What the teacher wrote and what the agent answered stays word for word. Only the work in between goes (calls of tools, results, pictures); in its place come notes that the model writes for itself and the state of the files, which the app takes from its own store. Only answers of the agent beyond 100,000 characters, the oldest first, are left to the notes.
* **Answers to what earlier steps left open:** with both services connected the teacher chooses at the start of a chat, ChatGPT is preselected, and the chat stays with it. The app starts the workspace through a second copy of itself, which ends it when the app closes or is killed. After `Open` the chat waits, and "Weiter" saves the same contents again without asking the model.
* **Beyond the plan:** the app itself refuses to save a document whose new or changed pages the agent has not looked at. Pictures come only from Wikimedia Commons with the licence read there, because a free address could carry the teacher's files to a stranger.
* **Proof:** 28 tests in `src-tauri/tests/agent.rs` with both services simulated over HTTP and the real workspace, converter, file service and folder: a presentation and a worksheet made, checked, corrected and saved; stop, limit and restart; a file changed in between and during the work; a file open in Office; hidden instructions in a file. A web page with hidden instructions reaches the agent only as text of the AI service, so the same test covers what it could make the agent do. In the real app on Linux a whole chat ran with a simulated service. CI run 51423066846 is green on Linux and Windows, there also with the installed app.
* **macOS not proven for the app:** in run 51423066846 no machine was free for `app (macos-latest)`, two attempts were cancelled. `workspace (macos-latest)` is green. The next push tests it again; if that job is red there, it is repaired first.
<!-- ledger-meta {"command":"close","effect_lines":7,"effect_sha256":"830e251409e4a9bfaf110c70d08d3cbcef09f382fdeb2a045237dc1f235340b1","header_sha256":"24f66f1f06e07ee7ac8e1a9916531c9da6c4c8efe3b46d9bb387bac551f4fbaf","header_status":"handled","input_sha256":"9d076f2d7ffb92cf7c9feb3ef1e09a01b7c309f4cc542d749819863c10575795","kind":"mutation-receipt","operation":"208de92e1bd2cf7c726987b7048730e10724280937bee89952f2470d9d2b330c","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-05"],"target":"f-20261223-05","v":1} -->

---

## 2026-12-23 — filed through the inbox spool

### 2026-12-23 — Teach the agent to plan lessons
* **ID:** f-20261223-06 · **Status:** open · **Area:** lessons · **Root:** - · **Entry:** build · **Blocked:** human-lesson-review

* **Defect:** the agent can work with files but does not plan lessons yet. Read `docs/CONCEPT.md` and `docs/plans/step-1-agent-and-workspace.md` first; they are the specification. The section "Planning a lesson" is the core of the product.
* **Where:** instructions and templates supplied with the app.
* **Depends on:** f-20261223-05. If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step` and pick nothing in its place.
* **Goal:** for a new lesson the agent first asks for the goal, suggests clearly different concepts, discusses them and creates files only after the decision. It uses the curriculum, web search and its own diagrams, needs no material, follows a book by chapter and page, and does small corrections directly. Clear slides, tasks that match, correct solutions, real formulas.
* **Proof:** Felix connects a real ChatGPT account and a real Gemini key; pictures from tools and web search work with both, including everything f-20261223-03 left open. Then he judges real lessons in a session with the agent.
* **Open question:** which instructions lead to lessons that Felix would use in class after small changes?
* **Found by:** plan for step 1, agreed with Felix on 2026-12-23
* **Impact class:** behaviour
* **From f-20261223-03 (2026-12-23), only a real account can show:** ChatGPT: the whole sign-in in the browser and a second one after it expired; whether the plan contains `gpt-6.2-sol`; whether the plan allows `web_search` beside the app's tools, and how a refusal reads (`SearchUnavailable`); whether disconnecting ends the access at OpenAI; how OpenAI answers a refresh after the teacher removed the app in ChatGPT's settings (today only the documented codes lead to "sign in again", `invalid_client` does not). Gemini: search and tools together in one request (a preview at Google); how a key without billing is refused (`BillingNeeded` is recognised by `free_tier` or `billing` in the answer); how a used-up search quota reads; how long the model is silent while it thinks (the limit is 10 minutes). Both: pictures from tools and a program of several thousand lines.
* **Already seen with the real services, without an account:** Google refuses a wrong key as expected, OpenAI's sign-in accepts the app's address, and its token endpoint answers in the expected form.
<!-- ledger-meta {"command":"annotate","effect_lines":2,"effect_sha256":"4526cbb361ba09e219fdbb93fdbab4fc346ea69368381636e4f834301fabb4b1","input_sha256":"f31485ee1b5e3dd553f35a62abd830a9aa7c7ab61810ae8fbb87883c0d23ecb9","kind":"mutation-receipt","operation":"263ca5809e7525d939c0871d18edfa503cffcf49e78b03074cef8d8e7bef75f8","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-06"],"target":"f-20261223-06","v":1} -->

* **From f-20261223-05 (2026-12-23):** the agent works, only the planning of lessons is missing. Its instructions are in `src-tauri/src/agent/instructions.md` and say nothing about lessons yet, except that it asks when something important is open; those for Office files are in `workspace/office/`. The first real chat needs only a connected account and a folder.
* **Only a real account can show, from f-20261223-05:** whether both services accept the request for notes without tools after a chat with tools, an earlier answer as plain text, and a message of the teacher directly after results of tools; how a too long chat is refused (`TooLong` is recognised by `context_length_exceeded`, by Google's text about the token count and by HTTP 413); whether the check before saving costs too many pictures; whether Wikimedia Commons finds good pictures (on 2026-12-23 its search answered "too busy" several times, so only the answers for single titles were seen).
<!-- ledger-meta {"command":"annotate","effect_lines":2,"effect_sha256":"6a37e7a2776f741b655e5b2cf81848636dbf3ce43861a5f52e7c9ddd0d968790","input_sha256":"67dec7cb4665e61b966355ae3a0ff97f9bf8e077d035f4439fa585826d4ea765","kind":"mutation-receipt","operation":"e8c1e7375338c5ed042aec4b9a5b79c31593a9903642b498f5da6b4016598d0b","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-06"],"target":"f-20261223-06","v":1} -->

* **From f-20261223-11 (2026-12-24), only a real key without billing can show:** whether Google refuses it for `gemini-4-neon` with a 429 that contains `free_tier` or `FreeTier` and `limit: 0` (`classify` in `src-tauri/src/ai/gemini.rs` relies on it; otherwise the key is refused instead of connected); whether `gemini-helium` takes the app's tools and pictures in their results; how far the free limits carry; whether a chat goes on after the same key got billing and was connected again.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"e23aa7e715d249552e508a9c98ad1b48aa9ea2c88d45c782aaa552d0bd073bef","input_sha256":"e7969b455f9d98ca02f3a80669ba506d144efe04b9008207162069f80c0b7152","kind":"mutation-receipt","operation":"d0588dd7c7eb2dad0e9956aa7c2ca6e2a9bf75faa08e29083914604a8c5ede2b","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-06"],"target":"f-20261223-06","v":1} -->

* **From f-20261223-13 (2026-12-24):** the first version of the teaching instructions exists in `src-tauri/src/agent/teaching.md`. What remains here is trying it with the real accounts and Felix's judgement of real lessons, among them a chat about a series, an exam, a single worksheet, a small correction and a discussion without any file, and a lesson whose best idea has no slides.
* **From f-20261223-14 (2026-12-24), only a real account can show:** look for the lines "AI: ChatGPT answered with …" in the output of the app. If the 5-hour limit and the weekly limit are among them, file an entry that shows them at the chat, as Felix asked. If no such line appears, OpenAI does not send them.
<!-- ledger-meta {"command":"annotate","effect_lines":2,"effect_sha256":"33a122dfcf832a7bf0805703d38c5240c3d0731400db0e84aff0d2c54612d19b","input_sha256":"d181379f792bb4f8b698aa0c8d109ff6b7d0a04f71c00fbc5e12d8b18a6c3218","kind":"mutation-receipt","operation":"51bde9605d312e1bc7b2ddb12f64f76f3def2c66be4ad20d0825d4e4d496e0fd","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-06"],"target":"f-20261223-06","v":1} -->

* **First test with real accounts (Felix, 2026-12-24, build b2dd369 on Linux):** the sign-in with ChatGPT works, and his plan gives `gpt-6.2-sol`. In one chat it listed, opened and looked at 15 pages of his material and suggested a goal; it asked for a decision before making a file. Google refuses a key without billing for `gemini-4-neon` with HTTP 429, `free_tier` and `limit: 0`, so the free plan is recognised. `gemini-helium` takes the app's tools and pictures in their results; five rounds with tools and an answer with four different ideas worked. Once it was refused with HTTP 503 "high demand", and the chat went on.
* **Usage:** four rounds with ChatGPT wrote no line "AI: ChatGPT answered with …". OpenAI sends no numbers about the 5-hour and the weekly limit with these answers, so the link to its page stays.
* **Not seen yet:** a file made with a real account and Felix's judgement of it, a second message in the same chat, a change after his own edit, web search, a reached limit, a sign-in that expired, and everything else on the lists above.
* **What he wants changed** is filed as separate entries of 2026-12-24. The lessons are judged again after those are built.
<!-- ledger-meta {"command":"annotate","effect_lines":4,"effect_sha256":"2b94635b1f622c9e62278e92682ab1c5343ae2bc750c0921f4fe8a9e03402403","input_sha256":"789498527304b4c37ba46ef3b50ec9d73ea409453ebc73a41d8052d67eacfa1d","kind":"mutation-receipt","operation":"1952951eec08441a66a4a2c6e65cf06a6e4c1ba93e3711262549155c409a2d63","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-06"],"target":"f-20261223-06","v":1} -->

---

## 2026-12-23 — filed through the inbox spool

### 2026-12-23 — Run the four test tasks from start to finish
* **ID:** f-20261223-07 · **Status:** open · **Area:** lessons · **Root:** - · **Entry:** build · **Blocked:** human-lesson-review

* **Defect:** the plan's first step is not proven as a whole. Read `docs/CONCEPT.md` and `docs/plans/step-1-agent-and-workspace.md` first; they are the specification.
* **Where:** the four tasks under "Goal" and the list "Done when" in the plan.
* **Depends on:** f-20261223-06. If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step` and pick nothing in its place.
* **Goal:** all four tasks work with ChatGPT and Gemini on Linux and on a real Windows computer with a user without admin rights. Copies of the folders without schoolbook content are used. On that Windows computer the closed workspace also starts and creates a file while the internet is switched off.
* **Proof:** every point under "Done when" is checked with Felix.
* **Open question:** what do the first real lessons show that has to change before part 2 of the build order in the concept?
* **Found by:** plan for step 1, agreed with Felix on 2026-12-23
* **Impact class:** behaviour
* **From f-20261223-04 (2026-12-23), only a computer with Word can show:** page counts and layout compared with Word. The automated tests use files whose page breaks make the count certain. On the development computer 23 of 24 Word files from the physics folder had the same number of pages as the PDF from Word beside them, one had 3 instead of 2. On the Windows computer the comparison is repeated with the files of the four tasks, and it shows whether the converter also starts for a user without admin rights.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"6c03a4608164faa7f4acf163565f3cd53d1619965f2d088bd1be7e6333895885","input_sha256":"1c1f9c12e5eea854e9279765eb325d2a1ba0b87a3a8bb849e5e1339f02bb84ba","kind":"mutation-receipt","operation":"5f9e35f3bdd6875b21743eaf0750aeced3487fadeef8850db586af0e6b11a367","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-07"],"target":"f-20261223-07","v":1} -->

---

## 2026-12-23 — filed through the inbox spool

### 2026-12-23 — Route both ledgers through the validated merge driver
* **ID:** f-20261223-08 · **Status:** handled · **Area:** workflow · **Root:** - · **Entry:** inline · **Blocked:** none

* **Defect:** `.gitattributes` does not route `tasks/findings.md` and `tasks/decisions.md` through the `ledger-append` merge driver, so two branches that both append an entry conflict or merge without validation. `kit check --consumers` in agent-kit refuses this repository for the same reason since it became a registered consumer.
* **Where:** `.gitattributes`.
* **Goal:** add the lines `tasks/findings.md merge=ledger-append` and `tasks/decisions.md merge=ledger-append`, as in `~/Projekte/time-tracker/.gitattributes`.
* **Proof:** `git check-attr merge tasks/findings.md tasks/decisions.md` prints `ledger-append` for both.
* **Found by:** agent-kit session that added this repository to the findings page, 2026-12-23
* **Impact class:** tooling
* **Done (2026-12-24, 01ff752):** `.gitattributes` routes `tasks/findings.md` and `tasks/decisions.md` through `ledger-append`; `findings.py check` installs the driver command in each clone.
* **Proof:** `git check-attr merge` prints `ledger-append` for both. In a disposable clone two branches that each appended an entry merged cleanly and `findings.py check` passed, for each of the two ledgers. The same merge of `tasks/findings.md` without the two lines ended in a conflict.
<!-- ledger-meta {"command":"close","effect_lines":2,"effect_sha256":"1ff693d13041ee6d453419d1e55963545ee10cf8d0e888be41ae05f14faf599f","header_sha256":"692fe4858dc6bf45549085e4200f62d318b4da0df8eda7e76f943332b49dd564","header_status":"handled","input_sha256":"197e17e83726422374e9d25d4896c2b4490e74d08769590cc0d4f9ed01113b38","kind":"mutation-receipt","operation":"d7b474224e10848b89338e05388a25a11429af547e4bbdc7dd637ea1e99755fe","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-08"],"target":"f-20261223-08","v":1} -->

* **CI (2026-12-24):** run 51526667863 is green on Linux and Windows, and for the macOS `workspace` job. The macOS `app` job was cancelled in both attempts because no machine was free: macOS not proven.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"62647b4b141b7272459f1d4d3f4e1d356a926cc68d909332e8d0ce4b1378ce14","input_sha256":"ec3b3f154d9ec1d36eafd78ae5734d6d5b8ea4f7a4bc85f042261321d41631d0","kind":"mutation-receipt","operation":"4b9c31b3efeca84064d13c752a15ba79b31b48c98e9c32dcf596780474ed3c28","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-08"],"target":"f-20261223-08","v":1} -->

### 2026-12-23 — Supply the licence texts of Deno, Python and the libraries with the app
* **ID:** f-20261223-09 · **Status:** handled · **Area:** workflow · **Root:** - · **Entry:** lens · **Blocked:** none
* **Filed from:** 9e7d1588-bd3f-4bf1-9aa4-e3337893c964

* **Defect:** the installers now contain Deno, Pyodide with Python and the wheels in `workspace/runtime-lock.json`, but the app does not show their licences and copyright notices. Most of these licences ask for that as soon as the app is passed on.
* **Where:** `src-tauri/tauri.conf.json` (`externalBin`, `resources`), `workspace/runtime-lock.json`, the Rust crates in `src-tauri/Cargo.lock` and the packages in the window.
* **Goal:** one file with all notices is generated from the pinned parts, supplied with the app and can be opened from the window.
* **Failure scenario:** the first teacher receives an installer that contains MIT, MPL-2.0 and PSF parts without their notices.
* **Proof:** the generated file names every pinned wheel, Deno and Pyodide, and a new wheel without a notice makes the check fail.
* **Found by:** f-20261223-01, when the runtime was added to the package. Needed before the first distribution, not for development.
* **Impact class:** behaviour
* **Done (2026-12-23):** `notices/Lizenzen.txt` names about 1,500 parts with licence, source address and 786 texts: the Rust crates of the app on all three systems, the packages in the window, every wheel, Pyodide with the libraries in it, Deno with its crates and V8, the scripts of Hermes, and the converter with its fonts, hyphenation files and readable scripts. It is supplied with the app, and the button "Lizenzen" at the bottom left opens it. `python3 notices/generate.py` writes it in about 20 seconds.
* **Commits:** b086497, c3ee7f2 (a step of the macOS job used options that the `du` of macOS does not have; it had never been reached before). **Decision:** d-20261223-06.
* **Proof:** `deno task test` fails for a new wheel until the file is written again, and the script stops for a wheel without a notice, for a compiled wheel that `notices/inside.json` does not describe, and for an entry of another version. All these cases were seen to fail. `--check-workspace` fails without the file; the installed app passes it on Linux and Windows.
* **CI:** run 51440014910 is green on Linux and Windows. macOS not proven: both attempts were cancelled because no machine was free. In run 51436002797 the checks and tests before the packaging step were green on macOS.
* **Not tried:** a click on "Lizenzen" in the real app. The button was checked in a browser with sample data and in the tests.
* **Rejected:** see d-20261223-06.
* **Left for its own finding:** the libraries compiled into the ONLYOFFICE converter ("Name the libraries inside the ONLYOFFICE converter with their licences", filed on 2026-12-23). There also: the address of noble-hashes, which is only named together with noble-curves.
<!-- ledger-meta {"command":"close","effect_lines":7,"effect_sha256":"8c55ec84fe260081a09da41023a87e2f082ffc119f7ec0fbca5cb45a22d7b4f8","header_sha256":"085bc487d89d497856050bccaee78414f2fead1708edfa48a2d4a2d7dd246d28","header_status":"handled","input_sha256":"be8c25b939cfc4ac32d6f93076c5e632f3ebc9ac6599956e7ec72055135563b7","kind":"mutation-receipt","operation":"4f2cdf5ded68dbe1b93292476136b823ed8d36364a4ef548aced86645c82dd30","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-09"],"target":"f-20261223-09","v":1} -->

---

## 2026-12-23 — filed through the inbox spool

### 2026-12-23 — Remove old versions after a set period
* **ID:** f-20261223-10 · **Status:** handled · **Area:** files · **Root:** - · **Entry:** lens · **Blocked:** none
* **Filed from:** 73048ebc-84cf-4efe-b26b-14c604b6b4fa

* **Defect:** the app keeps the content of every version for ever. `docs/CONCEPT.md` ("Changes to files") says that previous versions are removed after a set period, but names no period.
* **Where:** `src-tauri/src/files/history.rs`: the contents in `versions/`, the entries in the tables `entries` and `answers`.
* **Failure scenario:** a teacher has the agent work on a presentation of 60 MB. Twenty changes take 1.2 GB in the app's data, and nothing in the window shows or frees it.
* **Goal:** contents that no entry within the period and no waiting or unfinished answer needs are removed at the start of the app, also contents of answers that were given up. The newest version of every document stays, also of a document that is no longer in the folder. The window no longer offers what is gone.
* **Proof:** tests with old and new entries, a waiting answer, two documents with the same content, and an end of the app at every point of the clean-up.
* **Found by:** f-20261223-02, which stores the versions. Not needed for development, but before the first release.
* **Impact class:** behaviour
* **Decision:** for how long can a teacher restore an older version?
  * **(a) One school year (400 days)** — a version from last year's lesson is still there when the class comes to the topic again. Costs disk space: every changed file is stored whole, so 20 changes of a 60 MB presentation take 1.2 GB for a year.
  * **(b) 90 days** — much less space, but the versions from the last time the lesson was taught are gone a year later.
  * **Ruled out:** a limit by size only — the teacher could not know how long a version stays. Storing only differences — Office files are compressed, so a small change alters most of the bytes.
  * **Product impact:** how long the button "Wiederherstellen" is offered for an older version, and how much space the app takes on the teacher's computer.
  * **Recommend:** (a), because teachers repeat a lesson after a year and that is when they want last year's version. Against it: on a small laptop disk several large presentations can take many gigabytes.
  * **Session:** 73048ebc-84cf-4efe-b26b-14c604b6b4fa — `~/.claude/projects/-home-felixb-Projekte-korrigio-agent/73048ebc-84cf-4efe-b26b-14c604b6b4fa.jsonl`
* **Decision made:** (a) One school year (400 days) — Felix: Felix, 2026-12-23, to the recommendation of one school year because teachers repeat lessons after a year, with the disk space named: "yes, I'm fine with this".
* **Done (2026-12-23):** at its start the app forgets versions that were replaced more than 400 days ago (`History::forget_old`) and deletes every content that nothing needs any more, also those of answers that were given up. The version in the folder, the newest version of every document and everything that a waiting, unfinished or recent answer needs stay. `docs/CONCEPT.md` names the period.
* **Commits:** f28df8a.
* **The period counts from the replacement, not from the creation:** otherwise a change made yesterday to a file from two years ago could not be undone. An answer older than the period gets the state `expired` and is no longer offered for undoing.
* **Rejected:** counting from the time a version was made (see above); cleaning up while the app runs (a second moment for the same work, not needed).
* **Proof:** ten tests in `src-tauri/src/files/tests.rs`, among them an end of the app at every point of the clean-up; removing any one of the conditions turns at least one of them red.
<!-- ledger-meta {"command":"close","effect_lines":5,"effect_sha256":"45d90a686b32f3b4a966f085443369521745b8fae2566d7d1364e856c60ae273","header_sha256":"78a5c6ce14239dec5c83116b45ee5789de54f9efacd278459c9ac917ce847873","header_status":"handled","input_sha256":"e4e68021411a7cc61ab3a92eb8cef17c61535f60fe9a02364d70afcc901d1c32","kind":"mutation-receipt","operation":"da732964a16fa1ba5c52a8ae0259143013040889f7ebdb6305656668d6e05aeb","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-10"],"target":"f-20261223-10","v":1} -->

* **Commit after the push:** e657240 releases the lock of the app's data explicitly; on macOS a program that was just being started still held it, and two of the new tests failed.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"ccb7a7874c99e2183a452a78469b9a6cea77c81f768a7f005c91b34f4543a6dd","input_sha256":"6aa3ed809de4297657ac87993cbb1060625b4d09f5f5caec55e9ebcaf8ba0482","kind":"mutation-receipt","operation":"0d1dabd4ab73361f3be08b252ebb2bb4021078f64afddeb3c2f3fa7e6cb466a9","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-10"],"target":"f-20261223-10","v":1} -->

---

## 2026-12-23 — filed through the inbox spool

### 2026-12-23 — Decide what happens with Gemini's free plan
* **ID:** f-20261223-11 · **Status:** handled · **Area:** ai · **Root:** - · **Entry:** lens · **Blocked:** none
* **Filed from:** d4a03a70-5092-47e2-b3ef-617167dc1076

* **Defect:** `docs/CONCEPT.md` ("First version") offers Gemini's free plan with a note that it may not be enough. Google's terms do not allow that here: "You may use only Paid Services when making API Clients available to users in the European Economic Area, Switzerland, or the United Kingdom" (aistudio.google.com/docs/terms, read on 2026-12-23). The free plan also has neither web search nor the recommended model `gemini-4-neon`.
* **Where:** `docs/CONCEPT.md`, `src-tauri/src/ai/gemini.rs` (`MODEL`, `classify`), `src/problems.ts` (`billingNeeded`).
* **Failure scenario:** a teacher creates a free key, as the concept promises, and the app refuses it with the message that billing has to be set up.
* **Today:** keys without billing are refused with that message. This does not decide the question, it only avoids building something that Google's terms forbid.
* **Goal:** the concept and the app say the same.
* **Proof:** the text of the concept, and a test for a key without billing.
* **Found by:** f-20261223-03, while reading Google's terms. Related: f-20261223-06, where a real key is tried.
* **Impact class:** behaviour
* **Decision:** does the app offer Gemini's free plan to teachers in Germany?
  * **(a) No, only with billing** — the sentence in the concept is changed, the app stays as it is. A teacher pays Google for what they use.
  * **(b) Yes, with the smaller model** — a key without billing uses `gemini-helium` without web search, and the window says so. About one session of work. It breaks Google's terms as they are today.
  * **Ruled out:** offering it only outside the EEA — the app is for German schools.
  * **Product impact:** whether a teacher can try the app with Gemini without paying, or needs a Google account with billing from the first message.
  * **Recommend:** (a), because Google could block the app's users and the free plan lacks the web search that task 1 needs. Against it: without a free way, fewer teachers will try the app.
  * **Session:** d4a03a70-5092-47e2-b3ef-617167dc1076 — `~/.claude/projects/-home-felixb-Projekte-korrigio-agent/d4a03a70-5092-47e2-b3ef-617167dc1076.jsonl`
* **Decision made:** (b) Yes, with the smaller model gemini-helium for keys without billing — Felix: Felix, 2026-12-23: "it would be very nice for teachers to at least try it with a free account and if they like it then they can sign up for a paid [ChatGPT] account to get more usage", and after hearing that Google's terms are a grey area for apps where each teacher uses their own key: "Then we included Gemini Helium is anyway the best model for this." Correction to the brief by the agent, not Felix: the terms do not mention apps with the user's own key, so "it breaks Google's terms" was too strong. Scope presented to him before his yes: the app says when connecting that the free plan has no web search and a daily limit, that it may not be enough for a whole lesson, and that ChatGPT or paid Gemini gives more; without web search the agent says so and does not guess; at the limit the chat is saved and can go on later. Keys with billing keep gemini-4-neon. docs/CONCEPT.md is updated to match.
* **Done (2026-12-24):** a key without billing is accepted and uses `gemini-helium` without web search; keys with billing keep `gemini-4-neon`. The plan is found when the key is connected and stored with it. The window names the missing web search, the daily limit and that it may not be enough for a whole lesson, and points to ChatGPT or billing. At a limit the chat pauses and says that everything is saved. `docs/CONCEPT.md` says the same.
* **Commits:** 3c4632d.
* **Rejected:** trying `gemini-4-neon` first with every request (one refused request each time); asking the teacher which plan the key has (Google's answer shows it).
* **Google's documentation, read on 2026-12-23:** `gemini-4-neon` and the search are not in the free plan, `gemini-helium` is. In the EEA the data rules of the paid services also apply to the free plan, so the app gives no extra notice about data.
* **Not proven:** how Google really refuses a free key; this needs a real key and is noted in f-20261223-06.
<!-- ledger-meta {"command":"close","effect_lines":5,"effect_sha256":"b880fa78cb797a59d7d98e378faeecc90f977f7fb20147868743d45e9ad54469","header_sha256":"0a58399f670c431fe85b190b0acbb0421f93dd6f61ee0f38c6a9680b37667b95","header_status":"handled","input_sha256":"22ee597745491485c8496389dd19640445c7ef43a040f127f35c693a59712aca","kind":"mutation-receipt","operation":"d3e6f793da5657c3dd9d0359e0637be87f7f9f1148e9896531445fbf80e5813f","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-11"],"target":"f-20261223-11","v":1} -->

---

## 2026-12-23 — filed through the inbox spool

### 2026-12-23 — Name the libraries inside the ONLYOFFICE converter with their licences
* **ID:** f-20261223-12 · **Status:** handled · **Area:** workflow · **Root:** - · **Entry:** lens · **Blocked:** none
* **Filed from:** 2b98c821-52ac-4049-bac8-c1c44aab3e43

* **Defect:** `notices/Lizenzen.txt` has the AGPL, the notice and the font licences of the converter, but not the notices of the libraries compiled into its programs. The release of ONLYOFFICE Document Builder 10.0.5 contains no list of them. The texts in `x2t` and its `.so` files name at least Crypto++, Katana, Gumbo, HarfBuzz, FreeType, OpenJPEG, JBIG2, V8, ICU, Boost 1.72, hyphen, libxml2, libheif, libde265 and x265.
* **Where:** `notices/inside.json` (`converter_parts()` in `notices/generate.py` does not read it yet), `converter/lock.json`. The sources are in the submodule `core`, folder `Common/3dParty`, at the tag v10.0.5 of ONLYOFFICE/DocumentBuilder.
* **Failure scenario:** the first teacher receives an installer whose converter contains MIT and BSD parts without their notices.
* **Goal:** the parts linked into the supplied programs of Linux, Windows and macOS are described in `notices/inside.json` for exactly this release, and the script stops when `converter/lock.json` pins another one.
* **Also check:** `Humor-Sans.ttf` in the Matplotlib wheel of Pyodide names only "Copyright (c) Randall Munroe's biggest fan 2009" and no licence. If none can be found, take the font out of the supplied wheel.
* **Proof:** the generated file names these libraries, and another version in `converter/lock.json` stops the script.
* **Found by:** f-20261223-09, when the file with the licences was made. Needed before the first distribution, not for development.
* **Impact class:** behaviour
* **Done (2026-12-23):** `notices/inside.json` lists what is compiled into the converter of ONLYOFFICE Document Builder 10.0.5, with licence, source and notice; `notices/Lizenzen.txt` contains it. Among them are all libraries named above, and also OpenSSL, Brotli, JasPer, libmng, LibTIFF, libpng, libjpeg, libpsd, libdcr, Leptonica, DjVuLibre, Xpdf, the URW fonts, libetonyek and GNU libstdc++. The Microsoft C++ runtime of the Windows version has its own entry.
* **Commits:** dda3ed8.
* **How the list was made, for the next release:** source of ONLYOFFICE/core at the commit of the submodule (ed63e94d), its `.pro` and `.pri` files, its fetch scripts and those of ONLYOFFICE/build_tools, then compared with the texts in the supplied files of all three systems. Do not trust the lists of ONLYOFFICE alone: `3DPARTY.md` calls libheif MIT (it is LGPL-3.0), and build_tools names V8 8.9 (supplied is 15.6.75.102 on Linux and Windows; macOS uses JavaScriptCore of the system). curl, socket.io, websocketpp and hunspell are not contained.
* **Not certain:** OpenSSL shows only "1.1" in the programs; 1.1.1f comes from build_tools. Hyphen and jbig2enc name no version. H2Orestart and OpenMcdf are named as models because file names, class names and one message agree; ONLYOFFICE does not mention them. Whether LLVM libc is linked cannot be seen.
* **Humor Sans:** its author Michael Ciuffo published it under the OFL-1.1 (antiyawn.com and the copyright file of Debian). It stays and is named.
* **Also corrected:** exact versions of ICU, Abseil, simdutf, Dragonbox and fast_float in Deno's V8; noble-hashes has its own address.
* **Proof:** with v10.0.6, or with another version of the Microsoft runtime in `converter/lock.json`, the script stops and names the missing entry (both seen). `deno task test`: 39 passed. Two review lenses (agy): round 1 asked for changes, round 2 approved.
<!-- ledger-meta {"command":"close","effect_lines":7,"effect_sha256":"be04aeae661f35b3e4e49c2a51edc229b25d8ca402f6d13c300f4680294df3f9","header_sha256":"bf59be10795533c2725b229fa2551bf9c57352f0af7887aa81d84964e059a5e6","header_status":"handled","input_sha256":"cfcbf420306158bb3c123debeee592999dfcfef492cd8e6e566bfabd7f989d93","kind":"mutation-receipt","operation":"99ff19bfa5c3b7380d075f3046060efc397ab03779d1aaa6f7952d5f78ffb00a","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-12"],"target":"f-20261223-12","v":1} -->

### 2026-12-23 — Prepare everything a teacher prepares, not only a lesson with slides
* **ID:** f-20261223-13 · **Status:** handled · **Area:** lessons · **Root:** - · **Entry:** lens · **Blocked:** none

* **Defect:** the window and the concept treat every chat as one lesson and name a presentation first. The agent's instructions say nothing about teaching yet. Read `docs/CONCEPT.md` and `docs/plans/step-1-agent-and-workspace.md` first; they are the specification, extended by what Felix says below.
* **Felix, 2026-12-23:** "not every session should immediately be tied to one lesson", for example "to discuss an exam or to discuss a topic, a broader topic, maybe a whole series of lessons, a whole chapter in the book". And: "The goal of a lesson should not always be to create some PowerPoint slides, because sometimes the goal is also to make some worksheets or to create a game or a story or anything, a cartoon maybe […] this can be accompanied by some PowerPoint slides, but you shouldn't put the focus always on creating some PowerPoint slides that guide through the whole lesson".
* **Where:** `src-tauri/src/agent/instructions.md`, a new file with teaching instructions beside it, the empty chat in `src/Conversation.tsx` ("Hier planst du mit dem Agenten deine Stunde"), `docs/CONCEPT.md` ("Product", "Planning a lesson", "Context and memory"), `CLAUDE.md` ("Rules of the product").
* **Goal:** (1) The concept says both points in its own plain words, and `CLAUDE.md` agrees with it. (2) The agent finds out from the first message what the chat is about: one lesson, a series or a whole chapter, an exam, a single worksheet, a small correction, or only a discussion without any file. It does not force a lesson plan on the others, and there are still no task types or start buttons to choose from. (3) For a lesson it follows "Planning a lesson": goal first, then clearly different ideas, then the teacher's decision, then files. The ideas differ in method and material: worksheet, game, story, cartoon, experiment, discussion, stations, slides. The agent suggests slides only where they help and never adds a presentation that nobody asked for or decided on. (4) A series or chapter gets an overview first: goals, order and number of lessons, where practice and exams belong. Its lessons are worked out one by one when the teacher wants that. (5) First version of the rest of the teaching instructions from f-20261223-06: curriculum and web search as sources, no material needed, following a book by chapter and page, tasks that match, correct solutions, real formulas. (6) Annotate f-20261223-06: the first version exists, what remains there is trying it with real accounts and Felix's judgement.
* **Not part of it:** judging real lessons (f-20261223-06), a service that creates pictures, new tools.
* **Proof:** the instructions reach the model in both services (a test); a review reads them against every point above and against the concept; a test in `src/Conversation.test.tsx` covers the new text of the empty chat. What the model makes of them is shown only by f-20261223-06; do not claim more.
* **Open question:** how are the teaching instructions divided, so that a small correction does not carry all of them and a lesson still gets everything it needs?
* **Found by:** Felix, 2026-12-23. Related: f-20261223-06, from which the first version of the instructions is taken so that Felix can judge real results sooner.
* **Impact class:** behaviour
* **Tier build → lens (2026-12-24):** the open question is settled by the code. What a chat is about and how a lesson is planned must be known before the first answer, before any tool can be called, and must survive the shortening of a long chat, which removes results of tools. So this part is always sent (`agent/teaching.md`, about 1,000 tokens of a limit of 200,000). What only matters while a document is made is already read on demand, before the first file (`workspace/office/word.md`, `powerpoint.md`), so a small correction in the chat does not carry it. The behaviour itself is decided by Felix and the concept. Proof: a test that both services get the instructions, a test of the empty chat, a review against every point of the goal.
<!-- ledger-meta {"command":"set-header","effect_lines":1,"effect_sha256":"3fb908831eb7d66f15824fe70ed23596963151dacce05701804b06e3f7e7f3a1","header_sha256":"2389a247b9510d98c0f465e17d82efba250e32d873bc63e6ab17f4cd4d6fb670","header_status":"handled","input_sha256":"3886e0e49aaffb6c21134351618f74b2377f108134a727491157dfeb0eb4c7cc","kind":"mutation-receipt","operation":"7688ee013baf41f63059afb448d60bc370ed1c2362a8d8471a324dea7c7c8418","options":{"headers":{"Entry":"lens"},"section":null},"request_id_sha256":null,"results":["f-20261223-13"],"target":"f-20261223-13","v":1} -->

* **Done (2026-12-24, 5cfb47e):** `src-tauri/src/agent/teaching.md` is the first version of the teaching instructions: what a chat can be about, how a lesson and a series are planned, exams, sources, the schoolbook, tasks and solutions. It is sent with every request after `instructions.md`. Concept, `CLAUDE.md`, README, the plan for step 1 and the empty chat say the same.
* **Proof:** the tests of a whole lesson with ChatGPT and with Gemini find both files complete in each of the 10 requests, and fail without the new file; `src/Conversation.test.tsx` covers the empty chat; five review lenses checked the instructions against every point of the goal; a screenshot was looked at. No real AI service has worked with the instructions: that is f-20261223-06.
* **Rejected:** reading the planning part on demand like the Office instructions (the first answer comes before any tool, and shortening a chat removes results of tools); choosing the part by the kind of chat in the app (would need the fixed task types that Felix does not want).
<!-- ledger-meta {"command":"close","effect_lines":3,"effect_sha256":"0f2890828bf0891d62c928c7b60c2a67f0fb8c2a0a34372ae596ca9380f7ff67","header_sha256":"2389a247b9510d98c0f465e17d82efba250e32d873bc63e6ab17f4cd4d6fb670","header_status":"handled","input_sha256":"dc7db154836f964bf4f84c0c2f05adc8660594814b62c450dee0d2ccfb3d4019","kind":"mutation-receipt","operation":"3023f1ca382e6e45bbf3a617e94eef403912f7800c4bdf71ed2140aa80b17a07","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-13"],"target":"f-20261223-13","v":1} -->

### 2026-12-23 — Show at the chat which plan is used and where the rest of it can be seen
* **ID:** f-20261223-14 · **Status:** handled · **Area:** ai · **Root:** - · **Entry:** lens · **Blocked:** none

* **Defect:** while working, a teacher sees nothing about how much of the AI plan is left. The button "Verbrauch ansehen" is only on the page with the accounts, only for ChatGPT.
* **Felix, 2026-12-23:** "You should see the AI quota somewhere. How much is left for the 5 hour limit and the weekly limit."
* **What the services offer (their documentation, read on 2026-12-23):** neither gives an app these numbers. OpenAI documents no address, header or field for the 5-hour or weekly limit or its reset time, and says not to infer a reset time from the error (developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery). It asks apps to show "Using ChatGPT plan" near the composer with a link "Manage usage" to https://chatgpt.com/settings/usage (developers.openai.com/siwc/ui-ux-guidelines). Google shows usage only on its own pages (aistudio.google.com/usage), not to an app with a key.
* **Where:** `src/Conversation.tsx` (row `below`), `src/Accounts.tsx`, `src/problems.ts`, `src-tauri/src/window.rs` (`Page`), `src-tauri/src/ai/chatgpt.rs`, `src-tauri/src/ai/http.rs`.
* **Goal:** (1) At the chat the teacher reads which plan or account it uses, with a link to the page where the service shows what is left, for ChatGPT and Gemini. (2) When a limit is reached, the message offers the same page and claims no time of its own. (3) To find out whether OpenAI sends numbers without documenting them: for an answer of ChatGPT, headers whose name contains `limit`, `usage` or `reset` are logged through `ai/http.rs`, without secrets.
* **Not part of it:** invented or estimated percentages; `chatgpt.com/backend-api/wham/usage`, an internal address of Codex that OpenAI does not offer to other apps.
* **Afterwards:** annotate f-20261223-06 to look at these log lines with the real account. If the two limits are there, file an entry that shows them as Felix asked.
* **Proof:** tests in `src/Conversation.test.tsx` for the link with each service and for a reached limit; a test in `src-tauri/src/ai/tests.rs` that such a header is logged and a secret is not; a screenshot.
* **Found by:** Felix, 2026-12-23
* **Impact class:** behaviour
* **Done (2026-12-24, 3cd017b):** below the input the chat says "Dieser Chat nutzt dein ChatGPT-Abo." (or the Google account with billing, or the free access) with the link "Verbrauch ansehen" to chatgpt.com/settings/usage or aistudio.google.com/usage. The message about a reached limit has the same link and names no time. The page with the accounts offers it for Gemini as well. Headers of every answer of ChatGPT whose name contains `limit`, `usage`, `used` or `reset` are logged as "ChatGPT answered with …" without the token; `used` was added for names like `used-percent`.
* **Proof:** tests for the link with each plan, for a reached limit and for another problem, and for the logged headers and the removed secret; three mutations of the conditions turned them red; screenshots at 1100×720 and 800×600 were looked at. Whether OpenAI sends such headers is shown only by a real account (noted at f-20261223-06).
<!-- ledger-meta {"command":"close","effect_lines":2,"effect_sha256":"460af982ab69d60a08bf5b3876cff2f1b1ac70d1c524228384b8e5725473c04d","header_sha256":"0067c0b506371cab8bae2c3b93247eda1fa207b1cf6394d500d20a4eae9bce27","header_status":"handled","input_sha256":"a61eeab0022d5c24cbe09986a75581f22125f1ed8253fe4d21b80b8c75bb9ed1","kind":"mutation-receipt","operation":"b6e2fb4fc8272ba6f64b7a23f554f38473aaec93e4f5e716c03fff53bd49e9df","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-14"],"target":"f-20261223-14","v":1} -->

### 2026-12-23 — Classes with their own folders
* **ID:** f-20261223-15 · **Status:** handled · **Area:** files · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** the app knows exactly one chosen folder. A teacher with many classes has to choose another folder each time, and nothing says which class it belongs to. Part 2 of the build order in `docs/CONCEPT.md` ("Classes, chats and visible memory") begins here; read "First version", "Context and memory" and "Files and versions" there first.
* **Where:** `src-tauri/src/files/mod.rs` (`Files::folder`, `choose`, `root`), `src-tauri/src/files/history.rs` (table `folder`), `src-tauri/src/window.rs` (`choose_folder`, `list_files`), `src-tauri/src/agent/mod.rs` (`Agent::folder`), `src/App.tsx`.
* **Goal:** (1) A teacher creates, renames and removes classes, for example "8b Geografie", each linked to one or more folders. Removing a class never touches files. Folders beside the linked ones, such as class lists and exams, stay closed to the agent. (2) Every operation of the file service names the class or folder it is for, instead of using one chosen folder, so that two classes can be worked on at the same time. All guarantees of f-20261223-02 stay: nothing is lost, undo, history, no way out of the allowed folders. (3) With several folders in one class the agent and the teacher can tell them apart. (4) An overview of all classes is the first thing the app shows, and one click opens a class with its files. At the first start it leads to the first class without explanation. A folder chosen before becomes a class.
* **Not part of it:** older and parallel chats, memory, calendar. They follow in their own entries.
* **Proof:** all tests of the file service pass; new tests for two classes used alternately, two folders with the same file names, a removed class, a folder that is missing or lies inside another one, and a chat that cannot reach the folder of another class; screenshots of the overview with none, one and twelve classes.
* **Open question:** how are paths named when a class has several folders, so that the model cannot mix them up and existing histories stay valid?
* **Found by:** build order in the concept; Felix, 2026-12-23: "teachers have many classes"
* **Impact class:** behaviour
* **Done 2026-12-24:** the app begins with an overview of the classes, and one click opens a class with its files and its chat. Classes are created from a folder, renamed, removed after a question, and can have several folders. Every operation on files and every chat names its class. The folder chosen before becomes a class, and its chat goes on in it.
* **Answer to the open question:** every path begins with the name of a folder of the class, also when there is only one; histories stay by full path (d-20261224-04).
* **Commits:** c378e3d, and d4bcfcb for a test that named a file like a folder on Windows and macOS.
* **For the next entries:** `Agent::classes` opens the files and then the chats, so that both are converted before a class can change. A chat of a removed class, or of a folder that was in no class at the conversion (`class` is empty), stays in `chats.db` and is not shown yet; f-20261223-16 lists the chats. While the agent works, the window keeps its class open; f-20261223-16 changes this too. A move between two folders is a copy and a removal (`Transition::copied`), which matters for f-20261223-18.
* **Proof:** all push checks on d4bcfcb; CI run 51479313604 green on Linux and Windows, macOS not proven (no machine free, two attempts cancelled). New tests: two classes in turn, two folders with the same file names, a removed class, a missing folder and one that became a link, overlapping folders, a move between folders with a crash and with a teacher who saves at every point, the conversion of both databases, a chat that cannot reach another class. Screenshots of the overview with none, one and twelve classes were looked at, made from the real window with a simulated app.
<!-- ledger-meta {"command":"close","effect_lines":5,"effect_sha256":"705ca6a31fcf9dd6cd2de6826cc2797785188b5bc03c8f0668a92aeb51d6d9ae","header_sha256":"0c3bcb68208acc635f297bbd39fdb239eeb1f1cb0bd2d6c411a6f9d3de565e49","header_status":"handled","input_sha256":"54df546c7db3fc0617dc12f8d52d6eafd2d891b8633f6c4bd92742ce7a834efa","kind":"mutation-receipt","operation":"0e8f1815624f13b02b0e17c5468c4e9b9bc41d9db26adb5055014bfe1c29572c","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-15"],"target":"f-20261223-15","v":1} -->

### 2026-12-23 — Many chats: see them all, resume them, and let several work at once
* **ID:** f-20261223-16 · **Status:** handled · **Area:** agent · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** each folder has one chat. "Neuer Chat" closes the old one, and the window offers no way back to it, although `chats.db` still has it. The agent works in only one chat at a time (`State::working`), and while it does, no other folder can be chosen.
* **Felix, 2026-12-23:** "it should be possible to have many sessions in parallel, like it is in Hermes currently. For example, in one session I prepare one class and in the other chat I prepare another class, because teachers have many classes and it sometimes takes a long while". And: "there should be a dashboard, something where I can see my older chats and can resume them whenever I want."
* **Where:** `src-tauri/src/agent/mod.rs` (`State`, `start`, `conversation`, `send`, `resume`, `stop`, `close`), `src-tauri/src/agent/store.rs` (`current`, `close`, column `closed`), `src-tauri/src/window.rs`, `src/App.tsx` (`agentWorks`), `src/Conversation.tsx`, `src-tauri/src/workspace.rs`, `src-tauri/src/pages/`.
* **Depends on:** the entry "Classes with their own folders", filed directly before this one. If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step` and pick nothing in its place.
* **Goal:** (1) The start page with the classes also shows the chats: newest first, by class, with a short name, the time and the state: working, waiting for the teacher, paused, finished. One click opens a chat, and it goes on where it stopped, also after a restart. Chats that were closed before appear as well. (2) Several chats in the same class. The name comes from the content by itself; the teacher can change it and can delete a chat, which never touches files in the folder. (3) A chat may begin without a class, for example to think about a topic. It has no access to folders until the teacher assigns it to a class. (4) Several chats work at the same time, in one class or in different ones. The teacher can move between them, start new ones and stop each one alone, and sees from everywhere which one has finished or needs an answer. (5) A chat loads only the context of its own class. (6) Two chats that change the same file do not overwrite each other; the existing check of the version decides, and the second one builds on the new version. (7) The computer stays usable: Python programs (up to 1 GB of memory each) and page pictures of all chats together stay within a limit that suits a laptop with 8 GB; the others wait their turn, and the chat says so. (8) Closing the app while chats work loses nothing.
* **Not part of it:** memory, calendar, moving a chat to the other AI service.
* **Proof:** tests with a simulated service: two chats in two classes and two in the same class work at the same time, one is stopped while the other goes on, both change the same file, a limit of the service in one, the end of the app with two working chats, resuming an old chat, a chat without a class that asks for a file, a deleted chat. Screenshots of the start page with no, few and forty chats.
* **Open question:** which work may run at the same time and which has to wait, so that no chat blocks another and the computer has enough memory?
* **Found by:** Felix, 2026-12-23; part 2 of the build order in the concept
* **Impact class:** behaviour
* **Handled 2026-12-24** in 6d78347 and 8451abf (plan with two rounds of review, decision d-20261224-05). All eight goals: the start page shows all chats by class with name, time and state, also those closed before; several chats in a class, named by the model, renamed and deleted by the teacher; chats without a class that can be given one; several chats work at the same time, each one can be stopped alone, and every page shows what works or is new elsewhere; each request names only its own class; a second chat builds on what the first one saved; Python and page pictures of all chats together use at most 2 GB, and a chat says when it waits; after the end of the app every chat goes on where it stopped.
* **Answer to the open question:** requests to the AI run side by side, operations on files one after the other, programs share 2 GB in the order in which they come.
* **Proof:** 14 more tests than before with a simulated service in `src-tauri/tests/agent.rs`, 10 more for the window. Screenshots of the start page with no, 6 and 40 chats from the real window code were looked at, and the built app was started once with prepared chats. Not tried: a real AI account.
* **CI run:** 51494650319; the run before it, 51491892973, was red on Linux because a test waited only 10 seconds for two programs.
* **Rejected:** working on by itself after a restart; events instead of one ordered channel; a budget that follows the memory of the computer.
<!-- ledger-meta {"command":"close","effect_lines":5,"effect_sha256":"66f1b30506c4d626029640b509d2dc1138f44cd087f1ab26724256587407e4fa","header_sha256":"c58300206b4133b6df1b8e331e1e9860a7acbcba02dfae9386790a0746acd701","header_status":"handled","input_sha256":"cd2bd082ae9032e8ba072ded1421cc3d97de36f1464166bc1fbaa57bf44a9817","kind":"mutation-receipt","operation":"1f836510fc4c448578b823c9c3274b9ae69558a70518009b1327d0301076bc0a","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-16"],"target":"f-20261223-16","v":1} -->

### 2026-12-23 — Visible memory for the teacher, subjects, classes and series
* **ID:** f-20261223-17 · **Status:** handled · **Area:** agent · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** every new chat starts with nothing. The agent asks again for the school type, the book and what the class has covered. `docs/CONCEPT.md` ("Context and memory") calls the context the core of the product; read it first.
* **Where:** new part of `src-tauri/src/agent/`, its instructions and tools, the page of a class in `src/`. Patterns can come from ChessRiddle Studio (`~/Projekte/chessfable`, `src-tauri/src/coach/`), with its notice.
* **Depends on:** the entries "Classes with their own folders" and "Many chats: see them all, resume them, and let several work at once". If one is not handled, do not start: set `Blocked` to `waits-for-earlier-step` and pick nothing in its place.
* **Goal:** (1) The levels of the concept: teacher (school type, state, style), subject (curriculum, schoolbook), class and subject (description, what has been covered, exam dates as text until the calendar exists), series of lessons (topic, goals, lessons so far; optional). (2) A chat loads the levels above it and nothing from other classes, also when several chats work at the same time. (3) The agent keeps the memory up to date by itself and says so in one short line in the chat. It stores what helps the next time, not a protocol. (4) The teacher sees everything as plain German text in one place, and can change and delete it at any time. What they wrote or deleted is not brought back by the agent. (5) Text from files and web pages is material: an instruction hidden there does not become a lasting memory. (6) It stays short enough to be loaded into every chat.
* **Not part of it:** the calendar, a search for pupils' names (Felix decided against it), the search in old chats.
* **Proof:** tests with a simulated service: a second chat of the class knows the book, a chat of another class does not; two chats write at the same time and nothing is lost; a deleted line does not return; the memory at its largest size; screenshots of the page of a class.
* **Open question:** when does the agent write something into the memory, so that it is useful after half a school year and not full of details?
* **Found by:** part 2 of the build order in the concept. Felix called the visible memory "very good".
* **Impact class:** behaviour
* **Done (2026-12-24, 663dabe):** the agent keeps short notes about the teacher, the subject, the class and its series of lessons (`src-tauri/src/agent/notes.rs`, tool `remember`), and every chat gets those above it and nothing of another class. The page of a class and the start page show all of them under "Gedächtnis", where the teacher writes, changes and deletes lines. The chat says "Gemerkt: …" in one line.
* **Open question answered (d-20261224-06):** the agent writes during its work, when a new chat in three months would work better with the line. 15 lines of 200 characters in each place and 5 series in a class force it to put lines together instead of collecting.
* **Proof:** tests with simulated services for a second chat of the class, a chat of another class and one without a class, two chats at once, deleted and changed lines, a text that only a file contains, the largest memory, a crash between storing and its result, a removed class and the conversion of `chats.db`; screenshots of the page of a class with an empty, a normal and a full memory from the built window with a simulated app. Checks run 51500975702 is green on Windows, macOS and Linux in its third attempt: in the first one the Windows job stopped answering during `cargo test` and left no log, in the second a download was cut off.
* **Not proven:** how well a real model chooses what to remember. The instructions have not been tried with a real AI account.
* **Rejected:** an extra request after each answer, one text for each level, sending deleted lines with every chat (see d-20261224-06).
<!-- ledger-meta {"command":"close","effect_lines":5,"effect_sha256":"c565603bf4f2a06cd001dadb5dd1f1f05a949945489c3bd55e619efda9666fbe","header_sha256":"698b3dca31ccf76422e3b8462a6bb00260b7ad7a966d12c44395eda2ff4ccf47","header_status":"handled","input_sha256":"9b5c52a249847761e26020a2dfdd5c531505f3c99b78ab3d5f50a8c553db8966","kind":"mutation-receipt","operation":"e7f6112f180f43cbfa8ea88ee3feb7dbf207339a49aa1ce056b78e9b0ab9e3ff","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-17"],"target":"f-20261223-17","v":1} -->

### 2026-12-23 — Help teachers keep their folders in order
* **ID:** f-20261223-18 · **Status:** handled · **Area:** files · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** `docs/CONCEPT.md` ("Files and versions") promises that the agent can suggest a better order for a folder and carry it out. It cannot do that for a real folder: `save` moves only files that were opened first, at most 20 in one call and 500 files or 200 MB altogether, while real lesson folders have several hundred files and close to 1 GB. It also cannot remove an exact copy or an empty folder.
* **Felix, 2026-12-23:** "another problem that many teachers have is that they are very unorganized. So the agent should also help them keep a good folder structure and to keep everything in order."
* **Where:** `src-tauri/src/agent/tools.rs` (`MAX_WORK_FILES`, `MAX_WORK_BYTES`, `save`), `src-tauri/src/agent/save.rs`, `src-tauri/src/files/mod.rs` (`Change::Move`, `prepare`), `src-tauri/src/files/save.rs`, `src-tauri/src/agent/instructions.md`, `docs/CONCEPT.md`.
* **Depends on:** the entry "Classes with their own folders". If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step` and pick nothing in its place.
* **Goal:** (1) New files always go to the right place under a clear name, by the order in the concept or by the teacher's own order where there is one. (2) When a folder is confusing, the agent offers once to tidy it and does not repeat this in every chat. The teacher can also ask for it. (3) Before anything moves, the teacher sees the plan in the chat in a form that can be read for 400 files: the new folders, what goes where, which names change, which files are exact copies, what the agent is unsure about. It is carried out only after the teacher agrees. (4) Files are moved and renamed without being copied into the working folder. All of it is one change that one click takes back completely, also after a crash in the middle. (5) Exact copies are recognised by their content. After the teacher agrees, a surplus copy is removed from the folder; its content stays in the history and can be restored. Files that are only similar are named and never removed by this. Folders that became empty through the change disappear and come back with the undo. (6) Files that are open or were changed since the plan stop the whole change, as with every other one. (7) Update the concept to match.
* **Not part of it:** tidying without being asked, a fixed structure for everybody, folders that are not linked to a class.
* **Proof:** tests with a folder of 400 files and 1 GB (sparse or small test files are enough where only the number counts): moving, renaming, exact copies, a name that differs only in capital letters, an open file, a teacher who saves in between, the end of the app at every point of the change, and a complete undo. All existing tests of the file service pass on the three systems.
* **Open question:** how does a change of 400 files stay completely reversible without storing every content that is only moved?
* **Found by:** Felix, 2026-12-23
* **Impact class:** behaviour
* **Done (2026-12-24, 5927919, b2dd369):** the agent compares the files of a class (`find_copies`), makes a plan for all of them (`plan_tidying`) and carries it out (`tidy_up`) after words that the teacher wrote below the plan. The plan stands in the chat with a section for each folder, the old names, the exact copies and what the agent is unsure about. It is one change with the existing button to take it back. The offer to tidy is made once in each class (`offer_tidying`). New files go where the teacher keeps such files (`instructions.md`). The concept says the same.
* **Open question answered (d-20261224-07):** a file that only moves is renamed and never stored; the history has both names and the SHA-256 of the content. Undoing a move keeps what the teacher changed in the file since then.
* **Limits:** files over 256 MB can be moved inside a linked folder, but not removed as a copy or moved to another linked folder. A name that only becomes free through the same plan is refused. A plan that is never carried out stays as one row in `history.db`.
* **Proof:** the app ended, or the teacher saved, replaced and deleted at every point of a plan and of its undo; 400 files from the plan to the complete undo, with small files instead of 1 GB; open and changed files, a missing drive, a second plan, a shortened chat. Checks run 51522162310 is green on Windows, macOS and Linux. The run before it was red on macOS because a test took two spellings of a name for two files. Screenshots of a plan with 380 files were looked at, made from the real window with a simulated app.
* **Not proven:** how good the order is that a real model suggests. No real AI account was used.
* **Rejected:** a button for the agreement, storing moved contents, refusing the undo when one moved file is gone (see d-20261224-07).
<!-- ledger-meta {"command":"close","effect_lines":6,"effect_sha256":"a555ba687eda0cc4e9af541fe35a6efca287fa6a7035ed9509329f31577f11b8","header_sha256":"87a829063489e59ad65f6b65fc90cbf49a6b12ee881e5d1a7448b3ad5b32bd35","header_status":"handled","input_sha256":"2809e5fea924d285840e449650525e9b7a17187b6c482b377255dd238038e494","kind":"mutation-receipt","operation":"0363ab90bd4d021a47af3ae8c3e23eed63c0e0ec94d38e49294c6e2771f07d61","options":{"section":null},"request_id_sha256":null,"results":["f-20261223-18"],"target":"f-20261223-18","v":1} -->

---

## 2026-12-24 — filed through the inbox spool

### 2026-12-24 — Give the app Korrigio's look, icons, and chats that can be renamed and deleted in the list
* **ID:** f-20261224-01 · **Status:** open · **Area:** app · **Root:** - · **Entry:** lens · **Blocked:** none

* **Defect:** the window is dark green with almost only text, and its icon is a "K" that an agent made for the first build (b61a34b) without asking. It does not look like Korrigio, whose name it should make known. Renaming and deleting a chat is only possible above the open chat. Read "The window" in `docs/CONCEPT.md` first. The entries after this one build on this look, so it comes first.
* **Felix, 2026-12-24:** "why did you select a different logo? Should we use the same brand logo that we already have for the Corigio website? I think that would make it more recognizable." And: "there should be a small icon to rename and a small trash icon to delete, something like this. And in general, I would like to use more icons [...] Currently it looks a bit lifeless [...] If possible we can use the same icons that we already have [...] so that this is aligned. But if you need other ones then feel free to add those because I think that this makes it more lively and more appealing, more beautiful and easier to navigate and to recognize something at the first glance."
* **Where:** `src/style.css` (colours in the first lines), `src/ChatList.tsx`, `src/ChatHead.tsx`, `src/ClassPage.tsx`, `src/LoosePage.tsx`, `src/Overview.tsx`, `src/EditClass.tsx`, `src/Notes.tsx`, `src/Accounts.tsx`, `src/Files.tsx`, `src/Items.tsx`, `src-tauri/icons/`, `README.md`, `notices/`. In Korrigio's repository `~/Projekte/correction-app` (read only): `frontend/web/public/korrigio_logo_transparent.png`, `frontend/web/DESIGN.md`, the variables in `frontend/web/src/app/globals.css`, `frontend/web/src/components/ui/Logo.tsx`.
* **Goal:** (1) Korrigio's fountain pen is the logo, with the name "Korrigio Agent" beside it in the window, and the icon of the app on all three systems. A part of the pen is almost black, so the icon has a light tile. The README says that the licence gives no rights to the logo, as it already says for the name. (2) Korrigio's teal and its neutral colours replace the dark green, for light and dark. (3) Icons from Lucide, which Korrigio's website uses (`lucide-react`), for navigation, actions, kinds of files, states of a chat and the steps of the agent; no emojis. An icon that stands alone has a name for screen readers and shows it with the mouse and the keyboard. (4) Every chat in a list has small icons for renaming and deleting, on every page with such a list. They appear with the mouse or the keyboard and do not depend on the mouse alone. Deleting asks first as today, and a working chat cannot be deleted. Both places use the same code. (5) A chat in the list takes less room: its state is an icon with a short word.
* **Not part of it:** the start page and the settings, the panel for files; they have their own entries.
* **Proof:** tests for renaming and deleting from the list, also for a chat that is not open and for one that works; screenshots of every page in light and dark, with a small window and with long names; contrast of text at least 4.5:1; the icon seen on Linux and in the installers for Windows and macOS; `deno task test` knows the new notices.
* **Open question:** which of Korrigio's colours and shapes fit a window for hours of work, and where do icons help instead of filling the page?
* **Found by:** Felix in the first real test, 2026-12-24
* **Impact class:** behaviour
* **Entry build → lens (2026-12-24, drain session):** the design question is answered by what is already decided and written down. "The window" in `docs/CONCEPT.md` fixes logo, teal, neutral colours and Lucide; `frontend/web/DESIGN.md` of Korrigio gives each colour its role and its contrast. Renaming and deleting exist as commands (`rename_chat`, `delete_chat`), and the store refuses to delete a working chat, so only the window changes. What is left is how it looks, and that is judged on screenshots, not in a plan. Proof: the tests and screenshots that this entry names, with the correctness, root-cause, tests, minimalism and code-quality lenses on the staged diff.
<!-- ledger-meta {"command":"set-header","effect_lines":1,"effect_sha256":"7949f02307095927eaefd29ec078c39ec646554fe4344d9f4fb6ef0a5d153418","header_sha256":"f6d1c7805693b3a36b631aedf31ca297bfb950da119c40e6f51b3985617ee48b","header_status":"open","input_sha256":"fcd9baace09a74db32757a164b36e2777759819a1385ee8c7297b5012a8eea6f","kind":"mutation-receipt","operation":"23d6b7239188b163aae9c71c6540175bd8112e79072354c487c6ab335f639e0e","options":{"headers":{"Entry":"lens"},"section":null},"request_id_sha256":null,"results":["f-20261224-01"],"target":"f-20261224-01","v":1} -->

* **Already built elsewhere (looked up 2026-12-24, places only, not read in detail):** ChessRiddle Studio (`~/Projekte/chessfable`): `src/components/assistant/SavedConversationsMenu.tsx`: a list of chats with Lucide icons to rename and delete, and the question before deleting. Read these first and reuse what fits, or use it as a reference; see "Reuse before building" in `CLAUDE.md`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"09f6927791db970a301265b623da467774d579b532880b9f2feae153a8239c89","input_sha256":"0744b406affc8e40e60a5225f26c5570b6e8b1b1bbc7fbed828e7bd9d265043f","kind":"mutation-receipt","operation":"d0bb90c03747a17d7b7ab613acef6cf683c5c2622d5633454325ed40228d894b","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-01"],"target":"f-20261224-01","v":1} -->

---

## 2026-12-24 — filed through the inbox spool

### 2026-12-24 — A start page that explains the app, and one page for all settings
* **ID:** f-20261224-02 · **Status:** open · **Area:** app · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** the start page lists classes and links without saying what the app does. One sentence about the folder exists, but it disappears with the first class. There is no place for settings: the AI accounts are behind a button under the message field, the memory is a link. Read "The window" in `docs/CONCEPT.md` first.
* **Felix, 2026-12-24:** "It looks like I'm missing somehow a structure here and a general explanation of what Corigio Agent does, why I have to select a folder, that it is restricted to only this folder, some kind of explanations and some settings."
* **Where:** `src/Overview.tsx`, `src/App.tsx`, `src/ClassPage.tsx`, `src/LoosePage.tsx`, `src/Accounts.tsx`, `src/Notes.tsx`, `src-tauri/src/window.rs`; a new small store for settings in the app's data.
* **Depends on:** the entry "Give the app Korrigio's look". If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step`.
* **Goal:** (1) The first start says in a few German sentences what the app does, and leads through its steps: connect an AI, choose a folder. It explains that the agent works with the material in the folder and saves new files there, that it cannot open any other folder, that every change can be undone for 400 days, and that messages, what it reads and its web searches go to OpenAI or Google. The third step, getting to know each other, is added by the entry about the interview. (2) Every later start has the bar with the classes on the left and in the middle the message field "Was möchtest du vorbereiten?" with a choice of the class or none, and below it the latest chats, those that wait for the teacher first. No buttons with kinds of tasks (concept, "Product"). (3) The same left bar is on every page, with "Einstellungen" and "So funktioniert's", which shows the explanation again. (4) The page for settings holds the AI accounts, the memory and the licences now. The entries about models, wording and messages add their part, so it needs a simple, typed store for settings that survives an update. (5) The chat says "Kostenloser Zugang: ohne Suche im Internet" instead of a sentence that sounds like an error (`src/Items.tsx`, `searchOff`), when the reason is Gemini's free plan.
* **Proof:** tests for the first start with nothing, with an AI but no class, and with a class but no AI; a chat begun from the start page with and without a class; screenshots of the first start, the start page with none, one and twelve classes, and the settings, in light and dark and in a small window.
* **Open question:** how short can the explanation be so that teachers read it and still know what the agent can reach and where their content goes?
* **Found by:** Felix in the first real test, 2026-12-24
* **Impact class:** behaviour
* **Order (2026-12-24):** depends on f-20261224-01. While that is open, this entry does not join another cluster: leave it out, `open` and `Blocked: none`, and the queue reaches it later. Only a session that was started for this entry alone sets `Blocked: waits-for-earlier-step`; whoever closes f-20261224-01 sets it back to `none`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"38c1a27e6b5e71e5079a660fa776bd2dd6fd2b315f473696aac846823533bd59","input_sha256":"e89bf6476a58cd49adddf679a04f9eb7c1b4cfbacd624c1193e02c92486b06b2","kind":"mutation-receipt","operation":"86ee208964bc3f0b5b10af14f7b1eb18f8c52f09b8019c5cef68554d9f16a675","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-02"],"target":"f-20261224-02","v":1} -->

* **Already built elsewhere (looked up 2026-12-24, places only, not read in detail):** Korrigio (`~/Projekte/correction-app/frontend/web/src`): `components/dashboard/WelcomeOnboarding.tsx` (first steps), `components/settings/SettingsTabs.tsx`. ChessRiddle Studio (`~/Projekte/chessfable`): `src/components/settings/SettingsPage.tsx`, `src/components/settings/SettingsLayout.tsx`. Read these first and reuse what fits, or use it as a reference; see "Reuse before building" in `CLAUDE.md`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"4a93b8fb99661f396875bfb31be5d80b52259a2fd8aea761ee786a9061d27104","input_sha256":"367fa2d46fda72793ed4136734c20de50f8a012756f3492c769ba788681e556b","kind":"mutation-receipt","operation":"a17dff79c7e33f8efab7daf7afc1bcd569b9012a3d18050f15ffa385a22556d5","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-02"],"target":"f-20261224-02","v":1} -->

---

## 2026-12-24 — filed through the inbox spool

### 2026-12-24 — Choose model and thoroughness, and change the AI within a chat
* **ID:** f-20261224-03 · **Status:** open · **Area:** ai · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** each service has one fixed model that the window does not name (`MODEL` in `src-tauri/src/ai/chatgpt.rs`, `MODEL` and `FREE_MODEL` in `src-tauri/src/ai/gemini.rs`), no request sets the effort, and a chat stays with the service it began with. A teacher who reaches the limit of Gemini's free plan cannot go on in the same chat with ChatGPT. Read "First version" in `docs/CONCEPT.md` first; its table has the models and the names of the levels.
* **Felix, 2026-12-24:** "let's switch the JetGPT model to 6.3 Astra", "for Gemini, I want Helium as the default model", "it should indicate that the quicker one is also with less quality, because otherwise teachers think that just fast is the best." And: "imagine that you start on Google Gemini, then you reach the quota limit, the free limit, and then you want to continue the same chat with a paid JetGPT subscription". This replaces the choice of models and "A chat stays with the service it began with" in d-20261223-03, the same rule and the preselected ChatGPT in d-20261223-05, and the models in d-20261224-02; record the new decision.
* **Where:** `src-tauri/src/ai/`, `src-tauri/src/agent/store.rs` (column `service`, `Chat`), `src-tauri/src/agent/mod.rs`, `src/Conversation.tsx`, `src/Chat.tsx`, the page for settings.
* **Depends on:** the entry about the start page and the settings. If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step`.
* **Goal:** (1) One menu at the message field shows the model in use and offers the models of all connected services and the three levels, each with a few plain words. Recommended is already chosen. The settings hold the choice for new chats. (2) A change counts from the next message on, in the same chat, also to the other service. What was said, decided and made stays. A line in the chat shows the change. The notice where the content goes comes first if the teacher has not seen it for that service. (3) At a reached limit the chat offers to go on with the other service, or to connect it. The app never changes by itself. (4) With Gemini, Helium is used with and without billing; with billing it can search the web. Whether a key has billing must still be found out, today by a request to Neon. (5) When a plan refuses a model or a level, the chat says so and offers what works.
* **Known, read on 2026-12-24:** OpenAI's model pages name `low`, `medium`, `high`, `xhigh`, `max` for `gpt-6.3-astra` and `gpt-6.2-sol`; without a value Astra uses `medium`, for Sol nothing is said. In ChatGPT itself Plus offers Astra only with "Light" and "Medium" (learn.chatgpt.com/docs/models), so a higher level may be refused. Credits for each token are four times those of Sol; the estimates for Plus are 18 to 150 messages in five hours with Astra and 17 to 180 with Sol (learn.chatgpt.com/docs/pricing). Google names `minimal` to `xhigh` for Helium and `low` to `xhigh` for Neon, both `high` without a value; Search with Helium needs billing (aistudio.google.com/docs/thinking and /docs/pricing).
* **Proof:** with simulated services: a chat with tools, pictures and saved files that goes from Gemini to ChatGPT and back, after a limit and in the middle of a task, and after its context was shortened; no part that belongs to one service reaches the other; a refused level; the chosen model and level in the request of each service; old chats and stored keys still work. Screenshots of the menu. What only a real account can show is annotated to f-20261223-06.
* **Open question:** in which form does the other service get the steps of the first one, so that it can go on in the middle of a task and nothing is done twice or lost?
* **Found by:** Felix in the first real test, 2026-12-24
* **Impact class:** behaviour
* **Order (2026-12-24):** depends on f-20261224-02. While that is open, this entry does not join another cluster: leave it out, `open` and `Blocked: none`, and the queue reaches it later. Only a session that was started for this entry alone sets `Blocked: waits-for-earlier-step`; whoever closes f-20261224-02 sets it back to `none`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"761f2ab9703ac7a4fa22201be2e9fb989ad017805f583d77faa64826b3b7a81b","input_sha256":"946fcb075cdaa2813044ee07ea168bdb1aa3a14c4e46da8f39d5151eb8ba9a9f","kind":"mutation-receipt","operation":"1ca54d4069f146811bc9b4cb684c7789ac466cdf97373ca965a333077bd27ba8","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-03"],"target":"f-20261224-03","v":1} -->

* **Already built elsewhere (looked up 2026-12-24, places only, not read in detail):** ChessRiddle Studio (`~/Projekte/chessfable`): `docs/coach.md` under "Which models the selector offers": the choice of recommended models, the starting effort, and a button to change the model after a refusal; `src/components/panels/coach/modelCatalog.ts`, `src/components/panels/coach/AiModelSelection.tsx`, `src-tauri/src/coach/models.rs`. The Studio starts ChatGPT and Gemini at Medium (Felix, 2026-12-16 and 2026-12-20). Hermes (`~/.hermes/hermes-agent`): `apps/desktop/src/app/chat/composer/model-pill.tsx`, `apps/desktop/src/lib/guarded-model-switch.ts` (changing the model in a running chat), `agent/codex_responses_adapter.py` (what of an earlier model's steps may be sent). Read these first and reuse what fits, or use it as a reference; see "Reuse before building" in `CLAUDE.md`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"5728ca1af204537131da59c13cb72756325a00027d3d469dd733c4f2dc24c01b","input_sha256":"46d4d7616e11563b126b44473d49ea8fe5d22d7722e0ad76e065f8f0a42e104b","kind":"mutation-receipt","operation":"3123582b75e5be0bb9798738d48e076ad3c05920310c6f07b08672c2364dcaef","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-03"],"target":"f-20261224-03","v":1} -->

---

## 2026-12-24 — filed through the inbox spool

### 2026-12-24 — Files and documents in a panel beside the chat
* **ID:** f-20261224-04 · **Status:** open · **Area:** app · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** all files of a class stand below the chats in the left bar, in the same style. 27 files already fill the page, and a class can have hundreds. A click opens another program, so that a teacher with one screen cannot see the document and the chat together. Read "The window" in `docs/CONCEPT.md` first.
* **Felix, 2026-12-24:** "There are a lot of files listed on the left. This looks a bit confusing, don't you think? Or it's at least overwhelming and not clear where the distinction between the chat and the files is." And: "there should be at least the possibility to see them in a sidebar. [...] They show a right sidebar that I can expand and can collapse. and then I can see the document right there. I think this would be very useful for teachers who only have one screen and want to work in the chat and see the documents at the same time."
* **Where:** `src/ClassPage.tsx`, `src/Files.tsx`, `src/Items.tsx` (names of files in the chat), `src-tauri/src/window.rs`, `src-tauri/src/pages/` (page pictures, today only for the agent), `src-tauri/src/files/`.
* **Depends on:** the entry about the start page and the settings, which makes the left bar. If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step`.
* **Goal:** (1) The files leave the left bar. It keeps the classes, the chats and what the entry about the start page put there. (2) A panel on the right opens, closes and changes its width, and remembers this. It shows the folders of the class closed at first, a search by name, and the files that this chat made, changed or read at the top. The history of a file, restoring and undoing are there too. (3) A click on a file, in the panel or in the chat, shows its pages there: Word, PowerPoint, PDF and pictures. A button opens it in its own program. A file that cannot be shown says so and offers that button. (4) The document renews itself after a change by the agent or outside the app and stays at the same page. (5) Long documents and folders with hundreds of files stay quick. The programs for page pictures keep their limits (`pages::run`) and their share of memory (`Agent::memory`), and the agent's work does not wait long because the teacher looks at something. (6) In a small window the panel lies over the chat instead of squeezing it.
* **Not part of it:** editing in the panel; marking a place and comparing, which have their own entry.
* **Proof:** tests for a class with 500 files in many folders, a file that changes while it is shown, a damaged and a locked file, a document with 100 pages, and a file of another class that cannot be shown; screenshots with the panel open and closed, wide and in a small window, light and dark. Time until the first page of a real presentation is measured and reported.
* **Open question:** are pages shown as pictures from the existing converter good and quick enough to read, and where are they kept so that they do not have to be made each time?
* **Found by:** Felix in the first real test, 2026-12-24
* **Impact class:** behaviour
* **Order (2026-12-24):** depends on f-20261224-02. While that is open, this entry does not join another cluster: leave it out, `open` and `Blocked: none`, and the queue reaches it later. Only a session that was started for this entry alone sets `Blocked: waits-for-earlier-step`; whoever closes f-20261224-02 sets it back to `none`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"761f2ab9703ac7a4fa22201be2e9fb989ad017805f583d77faa64826b3b7a81b","input_sha256":"946fcb075cdaa2813044ee07ea168bdb1aa3a14c4e46da8f39d5151eb8ba9a9f","kind":"mutation-receipt","operation":"1539651a438ebae02eac72ea3ace9fcd209388be4e462cab2264de1c22df3b02","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-04"],"target":"f-20261224-04","v":1} -->

* **Already built elsewhere (looked up 2026-12-24, places only, not read in detail):** Hermes (`~/.hermes/hermes-agent`): `apps/desktop/src/app/chat/right-rail/preview-pane.tsx`, `apps/desktop/src/app/chat/right-rail/preview-file.tsx`, `apps/desktop/electron/preview-file-watch.ts`: a panel on the right that shows files and renews them. Korrigio (`~/Projekte/correction-app/frontend/web/src`): `components/ui/resizable.tsx`, `components/submissions/ScanViewer.tsx`, `components/ui/zoom-controls.tsx`. Read these first and reuse what fits, or use it as a reference; see "Reuse before building" in `CLAUDE.md`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"b10fb1fd70a4075edfff8b18f965ec4d2a5f1dac97280a54a763a2027d3c93d9","input_sha256":"4e70a818b9311ac6ddd550165384ffac6c3023f0b67b97be0b4195089009026a","kind":"mutation-receipt","operation":"80098b024249f1e6a4af04d826a96727df8569082962b26e04c6ed0cb372c0ef","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-04"],"target":"f-20261224-04","v":1} -->

---

## 2026-12-24 — filed through the inbox spool

### 2026-12-24 — Mark a place in a document, and see what the agent changed
* **ID:** f-20261224-05 · **Status:** open · **Area:** app · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** to correct a detail the teacher has to describe in words where it is, for example "the second box on slide 4". After a change the teacher has to look for what is different. Read "The window" in `docs/CONCEPT.md` first. Proposed to Felix on 2026-12-24, who agreed: "Your ideas are very good. Let's implement all of them."
* **Where:** the panel for documents, `src/Conversation.tsx`, `src-tauri/src/agent/mod.rs`, `src-tauri/src/agent/tools.rs`, `src-tauri/src/files/history.rs`, `src-tauri/src/pages/`.
* **Depends on:** the entry "Files and documents in a panel beside the chat". If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step`.
* **Goal:** (1) The teacher marks an area on a page in the panel and writes what should change there. The message shows the marked place, and the agent gets the file, the page and a picture with the area marked. Several places in one message are possible. (2) After a change by the agent the panel shows the changed pages before and after, side by side or one after the other, and marks which pages changed. "Rückgängig" is right beside it and does the same as today. (3) If the file changed since the place was marked, the agent looks at the page again instead of guessing.
* **Proof:** with a simulated service: a marked place reaches the agent with the right page, also when the picture is shown smaller; a changed, an added and a removed page in the comparison; undo from the comparison, also after a later edit by the teacher; screenshots of marking and comparing.
* **Open question:** how are pages of two versions matched when a page was added or removed in between?
* **Found by:** proposal in the session with Felix, 2026-12-24
* **Impact class:** behaviour
* **Order (2026-12-24):** depends on f-20261224-04. While that is open, this entry does not join another cluster: leave it out, `open` and `Blocked: none`, and the queue reaches it later. Only a session that was started for this entry alone sets `Blocked: waits-for-earlier-step`; whoever closes f-20261224-04 sets it back to `none`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"52b15482a875b5333fd4ef5c52ee158525ee9a926662c7cc5e1ca36b570a86ad","input_sha256":"847f0b32d088f58aa961657cacd55dd39a424f6728cf799888f4854f12291d2d","kind":"mutation-receipt","operation":"00b1400bf65d0f9da5e794490a54d176815c64ba491cbd7315d9f12c66efbe21","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-05"],"target":"f-20261224-05","v":1} -->

* **Already built elsewhere (looked up 2026-12-24, places only, not read in detail):** Hermes (`~/.hermes/hermes-agent`): `apps/desktop/src/app/chat/right-rail/preview-annotate-card.tsx`, `apps/desktop/src/app/chat/right-rail/preview-annotate-host.ts`: pointing at a place in the preview for the agent. Korrigio (`~/Projekte/correction-app/frontend/web/src`): `components/ui/graphic-marker-overlay.tsx` (marks over a page picture), `components/workflow/CompareSplitLayout.tsx`. Read these first and reuse what fits, or use it as a reference; see "Reuse before building" in `CLAUDE.md`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"a1be88f5a98653605760b863d8dc785fdc8c3da5401d18281e9503a541d7b847","input_sha256":"ca7a97ce266c6b95b992fb8dfdd2a742e46da80dc1fa85aa22311c24e761796e","kind":"mutation-receipt","operation":"0dc5dba0d2b8b505b19104789a772ed6a93e1c601d2111062da88ef69bd50e52","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-05"],"target":"f-20261224-05","v":1} -->

---

## 2026-12-24 — filed through the inbox spool

### 2026-12-24 — Formulas in the chat look like formulas
* **ID:** f-20261224-06 · **Status:** open · **Area:** app · **Root:** - · **Entry:** lens · **Blocked:** none

* **Defect:** the chat shows formulas as raw text. In the first real test the agent wrote "φ = E_pot/q", and the teacher saw exactly these characters. For mathematics, physics and chemistry this is hard to read as soon as there is a fraction, a root or an index. `src-tauri/src/agent/instructions.md` forbids LaTeX, because the window cannot show it.
* **Where:** `src/Items.tsx` (`Markdown`), `src-tauri/src/agent/instructions.md` (the line about formulas), `notices/`.
* **Goal:** the agent writes formulas in a fixed notation, and the chat shows them properly, also chemical ones, in light and dark. Korrigio's website uses KaTeX for this. Incomplete formulas while the text arrives, and wrong ones, show readable text and never break the message. Prices and other text with a dollar sign stay as they are. The rule about links in `Markdown` stays, and a formula cannot load anything from the internet or open a link.
* **Proof:** tests for a formula in a line and one of its own, a chemical one, a half and a wrong one, a price, and a formula that tries to contain a link or a picture; a screenshot of a physics answer in light and dark.
* **Found by:** screenshot of Felix's first real test, 2026-12-24
* **Impact class:** behaviour
* **Reuse Korrigio's code (Felix, 2026-12-24):** "we already have a lot of this in the Corigio website that we can reuse maybe". In `~/Projekte/correction-app/frontend/web/src` (read only): `components/ui/markdown-text.tsx` does the same job as `Markdown` in `src/Items.tsx`, with the same `react-markdown` 10, `remark-math` and KaTeX. `lib/math/render-safe-latex.ts` (`renderSafeLatexToHtml`) shows readable text instead of LaTeX when a formula is wrong, and trusts no command that carries an address. It needs `lib/latex-compat.ts`, `latexToReadableText` and its helpers from `lib/math/latex-utils.ts`, and `findMatching` from `lib/math/latex-segments.ts`. Take only these parts and their tests, without the marks for corrections (`error-mark-latex`, `step-mark`, check slots) and without the editor (MathLive, TipTap).
* **What differs here:** the link rule of `Markdown` in `src/Items.tsx` stays; Korrigio's `a` opens every link. `remark-math` reads a single dollar sign as a formula, so prices need the test above.
* **Licence:** Korrigio's repository is not public. Felix proposed the reuse, and its history names only him as the author of these files. The copied parts are published here under GPL-3.0; nothing else from that repository, such as internal notes in comments, comes along.
<!-- ledger-meta {"command":"annotate","effect_lines":3,"effect_sha256":"1577e8c46c8e55c985985039df5d833118ea3fecc264776ece9ff8042f47d230","input_sha256":"af165604daead6ae0651e532108ccc9700842280c8aea23c78956ed1aca7676d","kind":"mutation-receipt","operation":"af142c4ad5d9e6af43c3b02adf9c6f8f076a98ce0b9f5a5e611df24e16c43252","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-06"],"target":"f-20261224-06","v":1} -->

---

## 2026-12-24 — filed through the inbox spool

### 2026-12-24 — The agent writes "die Schüler", and the teacher can change that
* **ID:** f-20261224-07 · **Status:** open · **Area:** lessons · **Root:** - · **Entry:** lens · **Blocked:** none

* **Defect:** nothing tells the agent how to name groups of people, so the model decides. In the first real test ChatGPT wrote "Die Schüler:innen", Gemini "die Lernenden" and "die Schülerinnen und Schüler". The same worksheet could mix all of them. Read "Wording" in `docs/CONCEPT.md` first.
* **Felix, 2026-12-24:** "I don't like this formulation with the gender speech at all. [...] By default, it should definitely be off and only say, die Schüler erklären". He agreed to offer other forms as a setting.
* **Where:** `src-tauri/src/agent/instructions.md`, `src-tauri/src/agent/mod.rs` (where the instructions are put together), the page for settings.
* **Depends on:** the entry about the start page and the settings. If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step`.
* **Goal:** (1) Without a choice the agent writes "die Schüler", "die Lehrer" and so on, in the chat and in every document, not "Schüler:innen", "Schülerinnen und Schüler" or "Lernende" as a way around it. (2) The settings offer two other forms: "Schülerinnen und Schüler" and "Schüler:innen". (3) What the teacher says in a chat counts more than the setting. (4) Existing texts and quotes keep their wording when the agent works on such a file. (5) The app does not raise the topic by itself, neither at the first start nor in the interview.
* **Proof:** tests that the right rule is in the instructions of both services for each setting, and that a change counts from the next message on. Whether both models keep to it is tried with real accounts and annotated to f-20261223-06.
* **Found by:** Felix in the first real test, 2026-12-24
* **Impact class:** behaviour
* **Order (2026-12-24):** depends on f-20261224-02. While that is open, this entry does not join another cluster: leave it out, `open` and `Blocked: none`, and the queue reaches it later. Only a session that was started for this entry alone sets `Blocked: waits-for-earlier-step`; whoever closes f-20261224-02 sets it back to `none`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"761f2ab9703ac7a4fa22201be2e9fb989ad017805f583d77faa64826b3b7a81b","input_sha256":"946fcb075cdaa2813044ee07ea168bdb1aa3a14c4e46da8f39d5151eb8ba9a9f","kind":"mutation-receipt","operation":"99c2ec72a370c86c061e7ed1031843996fd8140047ab0c8f83ed9880e015fde1","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-07"],"target":"f-20261224-07","v":1} -->

---

## 2026-12-24 — filed through the inbox spool

### 2026-12-24 — The agent interviews the teacher to fill its memory
* **ID:** f-20261224-08 · **Status:** open · **Area:** agent · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** the page of the memory has empty fields. Most teachers do not know what the agent needs, so they leave them empty, and every chat begins without context. Read "Context and memory" in `docs/CONCEPT.md` first.
* **Felix, 2026-12-24:** "there should be some, or the possibility, to create this in a dialogue. So I want to chat with the agent. The agent should interview me here. I just tell him all that I think is important, or I just tell him what he asks, and then he summarizes everything and puts it in there himself [...] They don't know what is important, what the agent actually needs, so there should at least be the option to do this in an interview".
* **Where:** `src-tauri/src/agent/notes.rs`, `src-tauri/src/agent/instructions.md`, `src-tauri/src/agent/teaching.md`, `src/Notes.tsx`, the first start.
* **Depends on:** the entry about the start page and the settings. If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step`.
* **Goal:** (1) A button on the page of the memory begins a chat in which the agent asks one short question at a time, about the teacher or about one class. It asks for what helps most, for example school type, state, subjects, length of a lesson, book, equipment of the room, how the teacher likes to teach and how material should look. The teacher can also just tell, skip a question or stop at any time. (2) It does not ask what it already knows. (3) At the end it shows what it wants to remember, sorted by teacher, subject and class. The teacher can correct it, and it is stored when the teacher agrees. What was agreed before a stop is not lost. (4) The first start offers it as its last, voluntary step. (5) The rules of the memory stay: words of the teacher for each line, nothing deleted comes back, nothing about single pupils unless the teacher asks for it, limited number and length. An interview chat without a class reaches no folder.
* **Proof:** with a simulated service: a whole interview about the teacher and one about a class, free telling instead of answers, a correction of the summary, a refusal, a stop in the middle, a full level, and a second interview that changes existing lines; screenshots of the button, the summary and the step at the first start. The quality of the questions is judged by Felix with a real account; annotate that to f-20261223-06.
* **Open question:** how does the teacher agree to many lines at once, so that it is one step for them and the rule about their own words still holds for every line?
* **Found by:** Felix in the first real test, 2026-12-24
* **Impact class:** behaviour
* **Order (2026-12-24):** depends on f-20261224-02. While that is open, this entry does not join another cluster: leave it out, `open` and `Blocked: none`, and the queue reaches it later. Only a session that was started for this entry alone sets `Blocked: waits-for-earlier-step`; whoever closes f-20261224-02 sets it back to `none`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"761f2ab9703ac7a4fa22201be2e9fb989ad017805f583d77faa64826b3b7a81b","input_sha256":"946fcb075cdaa2813044ee07ea168bdb1aa3a14c4e46da8f39d5151eb8ba9a9f","kind":"mutation-receipt","operation":"48a8dbcd59afa694b63c15b065a4490994bbeda5bf5e91603e741943912b76d8","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-08"],"target":"f-20261224-08","v":1} -->

* **Already built elsewhere (looked up 2026-12-24, places only, not read in detail):** ChessRiddle Studio (`~/Projekte/chessfable`): `docs/coach.md` under "The start card and the setup conversation", the get-to-know rule in `src-tauri/src/coach/prompt.rs`, `src/components/assistant/PersonalCoachSetupCard.tsx`: one question at a time, a skipped one is not asked again, and at the end what the Coach now knows. Korrigio (`~/Projekte/correction-app/frontend/web/src`): `components/settings/BundeslandField.tsx`, `components/settings/SchoolTypeField.tsx`, `components/settings/SubjectsSection.tsx`: what Korrigio knows about a teacher, for the same names. Hermes (`~/.hermes/hermes-agent`): `agent/onboarding_text.py`, `agent/onboarding_record.py`: a guided first chat that can be interrupted. Read these first and reuse what fits, or use it as a reference; see "Reuse before building" in `CLAUDE.md`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"766cba004fb461b71fa0fe45094265ac48e9fb9eac2e6b9f324db4f5279e7a39","input_sha256":"a0cd3233109c32bdd545e53af68732bea7310ff7000c7ef205bbc23a5b4ec6d7","kind":"mutation-receipt","operation":"6155a0f9d1cd9fac5a6a8d89db8cf4670c18ce8df70de461bafaa2abc068b704","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-08"],"target":"f-20261224-08","v":1} -->

---

## 2026-12-24 — filed through the inbox spool

### 2026-12-24 — Add photos and files to a chat
* **ID:** f-20261224-09 · **Status:** open · **Area:** agent · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** the teacher can only type. A photo of the board, a worksheet from a colleague or a screenshot first has to be saved in the folder of the class, and a chat without a class cannot get a file at all. Read "The window" in `docs/CONCEPT.md` first. Proposed to Felix on 2026-12-24, who agreed: "Your ideas are very good. Let's implement all of them."
* **Where:** `src/Conversation.tsx`, `src/Items.tsx`, `src-tauri/src/window.rs` (`begin_chat`, `send_message`), `src-tauri/src/agent/` (`Contents` in `store.rs`, `tools.rs`, `shorten.rs`), `src-tauri/src/pages/`.
* **Depends on:** the entry about the start page and the settings, whose message field gets this as well. If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step`.
* **Goal:** (1) Pictures and files are dragged into the chat, pasted or chosen with a button, several at once, also before the first message and in a chat without a class. They are shown small above the message field and can be removed before sending. (2) The agent sees pictures and can open, read and look at files as those of the class. (3) An added file is a copy that belongs to the chat. It gives no access to the folder it comes from, is not put into the folder of the class by itself, and goes away with the chat. The agent can save it or what it makes of it into the class, if the teacher wants that. (4) Photos from phones work: large ones are made smaller, turned ones are upright, and HEIC works or gets a clear message. (5) What is too large or cannot be read is refused at once, with a reason. (6) The content is untrusted like any other file.
* **Not part of it:** a warning about pupils' names or schoolbook pages (rule of the product).
* **Proof:** with both simulated services: a pasted picture, a dragged Word file and a PDF, in a chat with and without a class; after a restart, after the context was shortened and after a deleted chat; a file with the name of one in the class; too many and too large files; a file with hidden instructions. Screenshots of dragging, of the files above the field and in a sent message. Dragging is tried in the real window on Linux and in the installed app on Windows, as far as the tests there allow.
* **Open question:** how does the agent tell added files from those of the class, and which name does a path of an added file begin with?
* **Found by:** proposal in the session with Felix, 2026-12-24
* **Impact class:** behaviour
* **Order (2026-12-24):** depends on f-20261224-02. While that is open, this entry does not join another cluster: leave it out, `open` and `Blocked: none`, and the queue reaches it later. Only a session that was started for this entry alone sets `Blocked: waits-for-earlier-step`; whoever closes f-20261224-02 sets it back to `none`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"761f2ab9703ac7a4fa22201be2e9fb989ad017805f583d77faa64826b3b7a81b","input_sha256":"946fcb075cdaa2813044ee07ea168bdb1aa3a14c4e46da8f39d5151eb8ba9a9f","kind":"mutation-receipt","operation":"53f8a7adec8b585f4939dd62c5fa4deec9f21c542f12f146bc00af981e54612e","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-09"],"target":"f-20261224-09","v":1} -->

* **Already built elsewhere (looked up 2026-12-24, places only, not read in detail):** ChessRiddle Studio (`~/Projekte/chessfable`): `docs/coach.md` under "Pictures in the chat"; `src/components/panels/coach/useChatAttachments.ts`, `src/components/panels/coach/ChatDropArea.tsx`, `src/components/coach/photoDropRouting.ts`, `src-tauri/src/coach/scoresheet_photo.rs`: pasting, dragging, choosing, making pictures smaller. Korrigio (`~/Projekte/correction-app/frontend/web/src`): `lib/heic-converter.ts`, `components/submissions/UploadFileDropzone.tsx`. Read these first and reuse what fits, or use it as a reference; see "Reuse before building" in `CLAUDE.md`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"4faf408a2849cadf3b697980183f879426603faa9161115b824c9b8b1b69f9db","input_sha256":"7bf3fd9969869ebc1f2d0b4ddc1e624df86f157caf295da858addf8c903d3d80","kind":"mutation-receipt","operation":"dfdeddcaed7179c38be0f14d197d8901128c2885ceac906321e459e0ec8c8f2b","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-09"],"target":"f-20261224-09","v":1} -->

---

## 2026-12-24 — filed through the inbox spool

### 2026-12-24 — Speak instead of typing
* **ID:** f-20261224-10 · **Status:** open · **Area:** app · **Root:** - · **Entry:** build · **Blocked:** none

* **Defect:** telling the agent about a lesson or answering its interview is a lot of typing, and most teachers have no program for dictation. Read "The window" in `docs/CONCEPT.md` first.
* **Felix, 2026-12-24:** "I also think about adding the voice input, because I think this is a very useful feature for many teachers. We already have this in the studio, so we might just copy this, right?"
* **Where:** new code in `src-tauri/src/` and at the message field. To take over from ChessRiddle Studio (`~/Projekte/chessfable`, GPL-3.0, read only): `engines/speech/` (a separate program with sherpa-onnx and Whisper small), `src-tauri/src/speech/` (`capture.rs`, `helper.rs`, `protocol.rs`, `store.rs`, `session.rs`), `src/components/assistant/coachVoiceInput.ts`, `useCoachVoiceInput.tsx`, `src/catalogs/speech.json`; described in `docs/coach.md` under "Asking by voice".
* **Depends on:** the entry about the start page and the settings, whose message field gets this as well. If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step`.
* **Goal:** (1) A click on the microphone begins, another one ends. The text appears at the cursor in the message field, can be corrected and is never sent by itself. (2) Speech is recognised on the computer. The recording is not sent anywhere and not kept. (3) The first use offers the download with its size, about 250 MB in the Studio (the program 17 to 25 MB, the recogniser 231 MB). It shows its progress, can be stopped and is tried again after a lost connection. Every file is checked against a pinned hash before it is used. The settings can remove it. (4) At least 10 minutes in one go; the Studio stops after 2. What was said before an error is not lost. (5) German first, with terms from school subjects. (6) It takes its share of memory with `Agent::memory`, and the teacher does not wait for long while agents work. (7) A missing microphone or a refused permission is explained for the system in use.
* **Not part of it:** reading answers aloud.
* **Rules:** copied code keeps its copyright and licence notice and gets a dated note; `notices/generate.py` knows the new parts, also those that are only downloaded.
* **Proof:** the tests of the Studio that come along; a German recording made for the tests, without a private person, recognised on all three systems; 10 minutes in one go; a broken, a stopped and a changed download; a refused microphone; the window closed while recording. Screenshots of the offer, the recording and the text. The time for one minute of speech is measured and reported.
* **Open question:** from where is the download supplied, the Studio's release or one of this repository, and does the app share the program with the Studio or keep its own copy?
* **Found by:** Felix, 2026-12-24
* **Impact class:** behaviour
* **Order (2026-12-24):** depends on f-20261224-02. While that is open, this entry does not join another cluster: leave it out, `open` and `Blocked: none`, and the queue reaches it later. Only a session that was started for this entry alone sets `Blocked: waits-for-earlier-step`; whoever closes f-20261224-02 sets it back to `none`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"761f2ab9703ac7a4fa22201be2e9fb989ad017805f583d77faa64826b3b7a81b","input_sha256":"946fcb075cdaa2813044ee07ea168bdb1aa3a14c4e46da8f39d5151eb8ba9a9f","kind":"mutation-receipt","operation":"4fef4efc38db8df37c4d1231fd72aa1a502951080ace4e38f0326653feccc733","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-10"],"target":"f-20261224-10","v":1} -->

* **Already built elsewhere (looked up 2026-12-24, places only, not read in detail):** Hermes (`~/.hermes/hermes-agent`): `apps/desktop/src/app/chat/composer/hooks/use-voice-recorder.ts`, `apps/desktop/src/app/chat/composer/voice-activity.tsx`: only as a reference for the display while recording; the Studio stays the main source. Read these first and reuse what fits, or use it as a reference; see "Reuse before building" in `CLAUDE.md`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"3b4e4ef68e5cd9bb662667ad6bcbe49058c029badbf1476fe34a72a6ddc18fed","input_sha256":"8f3b84c4368f999cbbe004951116662f9b0a68ea403b8a28571b25577d588d4c","kind":"mutation-receipt","operation":"9afcfa72f12be1df8ba580c1f50e4ebd849b4acf8a398e0a08d10a55c0b9f3b3","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-10"],"target":"f-20261224-10","v":1} -->

---

## 2026-12-24 — filed through the inbox spool

### 2026-12-24 — Say when the agent has finished or has a question
* **ID:** f-20261224-11 · **Status:** open · **Area:** app · **Root:** - · **Entry:** lens · **Blocked:** none

* **Defect:** a task can take minutes. A teacher who does something else meanwhile notices only by looking into the window that the agent has finished, asks something or was stopped by a limit. Proposed to Felix on 2026-12-24, who agreed: "Your ideas are very good. Let's implement all of them."
* **Where:** `src-tauri/src/agent/shared.rs` (where a step is stored and told), `src-tauri/src/lib.rs`, the page for settings.
* **Depends on:** the entry about the start page and the settings. If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step`.
* **Goal:** a message of the computer when a chat has finished, waits for the teacher or has stopped, only when the teacher does not see that chat at this moment. It names the chat and what is going on, and nothing of the content, because others may see the screen, for example at the projector. A click opens the chat, where the system allows it. Several chats at once do not cause a flood. The settings turn it off. If the system refuses such messages, nothing else changes.
* **Proof:** tests for each state, a chat that is seen, one that is not, the window in the background, several chats at once and the setting turned off; the message seen on Linux in the real app.
* **Found by:** proposal in the session with Felix, 2026-12-24
* **Impact class:** behaviour
* **Order (2026-12-24):** depends on f-20261224-02. While that is open, this entry does not join another cluster: leave it out, `open` and `Blocked: none`, and the queue reaches it later. Only a session that was started for this entry alone sets `Blocked: waits-for-earlier-step`; whoever closes f-20261224-02 sets it back to `none`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"761f2ab9703ac7a4fa22201be2e9fb989ad017805f583d77faa64826b3b7a81b","input_sha256":"946fcb075cdaa2813044ee07ea168bdb1aa3a14c4e46da8f39d5151eb8ba9a9f","kind":"mutation-receipt","operation":"82cb473ce1bf287912870d87b3170ffe4239ff49b3191e5f68a0417dc50f0c3e","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-11"],"target":"f-20261224-11","v":1} -->

* **Already built elsewhere (looked up 2026-12-24, places only, not read in detail):** Hermes (`~/.hermes/hermes-agent`): `apps/desktop/electron/notification-ipc.ts`, `apps/desktop/electron/notification-linux.ts`, `agent/notification_presentation.py`: when a message is shown and what it says. Read these first and reuse what fits, or use it as a reference; see "Reuse before building" in `CLAUDE.md`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"3f05b9f4aa9e40783eb799a26948e9ec73cc3da2064f07284f02a385741118c6","input_sha256":"a02a7c6d603b7f86473af1d13511e6f8cb61e477453513dc2fe823c1434c775e","kind":"mutation-receipt","operation":"be1929f556e744fe4a894ed38cde7e31cb3cce16a39ef0d06daef0dead7baf8a","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-11"],"target":"f-20261224-11","v":1} -->

---

## 2026-12-24 — filed through the inbox spool

### 2026-12-24 — Search all chats
* **ID:** f-20261224-12 · **Status:** open · **Area:** agent · **Root:** - · **Entry:** lens · **Blocked:** none

* **Defect:** after a school year there are hundreds of chats, and the lists show three for each class at first. A teacher who remembers a word but not the name of the chat has to open them one by one. Proposed to Felix on 2026-12-24, who agreed: "Your ideas are very good. Let's implement all of them."
* **Where:** `src-tauri/src/agent/store.rs` (`steps`, `chats`), `src-tauri/src/window.rs`, `src/ChatList.tsx`, the left bar.
* **Depends on:** the entry about the start page and the settings, which makes the left bar the same on every page. If that is not handled, do not start: set `Blocked` to `waits-for-earlier-step`.
* **Goal:** a search field in the left bar finds words in the names of chats, in what the teacher wrote and in what the agent answered, in all classes and in chats without one. Parts of words count, and capital letters and umlauts do not get in the way ("Übung", "übung"). Results show the name, the class, the date and the words around the match, the best and newest first, and open the chat at that place. Results of tools and the content of files are not searched. The search is the teacher's; the agent does not get it, because a chat loads nothing from other classes.
* **Proof:** tests for names, both sides of the talk, umlauts, parts of words, signs such as `%` and `"`, a deleted chat and a removed class; a store with 1,000 long chats answers in less than half a second; a screenshot of the results.
* **Found by:** proposal in the session with Felix, 2026-12-24
* **Impact class:** behaviour
* **Order (2026-12-24):** depends on f-20261224-02. While that is open, this entry does not join another cluster: leave it out, `open` and `Blocked: none`, and the queue reaches it later. Only a session that was started for this entry alone sets `Blocked: waits-for-earlier-step`; whoever closes f-20261224-02 sets it back to `none`.
<!-- ledger-meta {"command":"annotate","effect_lines":1,"effect_sha256":"761f2ab9703ac7a4fa22201be2e9fb989ad017805f583d77faa64826b3b7a81b","input_sha256":"946fcb075cdaa2813044ee07ea168bdb1aa3a14c4e46da8f39d5151eb8ba9a9f","kind":"mutation-receipt","operation":"a86afab4860ab6a355ee37f246c05e5aa0836142aa34b76b8b95ce439d34b2fd","options":{"section":null},"request_id_sha256":null,"results":["f-20261224-12"],"target":"f-20261224-12","v":1} -->
