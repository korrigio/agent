# Step 1: agent and closed workspace

Plan for the first step of the build order in [CONCEPT.md](../CONCEPT.md). Status: 23 December 2026,
not started.

## Goal

In a plain chat window, a teacher allows a folder about electric and magnetic fields and does three
tasks:

1. "Make a presentation and a worksheet about the capacitor from this." The agent reads the material,
   creates both files, checks the pages and corrects them.
2. "Finish section 1.4 in my presentation." The agent continues in the existing file. The teacher
   edits it in PowerPoint, asks for another change, and the agent builds on those edits.
3. "What could be better in this presentation? Improve it." The agent names the weak points, such as
   small pasted text, crowded slides, missing steps or unfinished sections, and creates an improved
   new file. The old one stays as it is.

A second folder about mechanics, with about 400 files from many sources, tests something else: the agent
has to find the right pieces, notice copies and near-copies, and leave out what does not fit. Task:
"Make one coherent lesson about acceleration from this, with a worksheet and a solution."

Every version can be restored.

Not part of this step: classes, memory, calendar, polished interface, installer, signing.

## What real folders look like

A look at real physics and mathematics folders showed:

- lesson folders with several hundred files and close to 1 GB, and single presentations of 60 MB
- mostly PDF and `.docx`, then `.odt`, `.ppsx` and `.pptx`
- all files of a topic in one folder, ordered by numbers in the name
- PDF copies beside the Word files
- class lists and exams in folders beside the lessons
- Much of the content is in pictures: excerpts and tasks pasted into slides, Word files with nothing
  but figures, scanned PDFs without any text
- formulas, field line drawings, experiment instructions, grids for drawing and tables to fill in
- a fixed personal style: numbered headings, short marks for experiments, key sentences in colour
- worksheets with a separate solution file
- slides that hold only one picture or nothing at all, probably as pauses for talking or writing on the
  board

This has consequences:

- The app never copies a whole folder. It lists the files and copies only those the agent opens.
- The agent has to look at pages as pictures. Text alone would miss most of the material.
- Formulas in new files are real, editable formulas. Diagrams are drawn by code or taken from the
  teacher's own files.
- The agent keeps the teacher's structure, numbering, names and marks. It does not copy weaknesses:
  existing files are material to improve, not a standard for quality.
- An empty or sparse slide can be intended. The agent asks before it removes or fills one.
- The material is mixed: some files are the teacher's own, others come from colleagues or publishers.
  The agent does not assume that everything in a folder shows the teacher's style.

## Parts

| Part | Task |
| --- | --- |
| App shell | Tauri window with a plain chat, folder choice, list of files and their history |
| AI connections | ChatGPT sign-in and Gemini key, copied from ChessRiddle Studio and separated from its credential store and names |
| Agent loop | many rounds, tools, pictures in tool results, retry after errors, shortening of long chats, stop and continue |
| File service | the only part that touches the teacher's folders |
| Closed workspace | runs the agent's Python code |
| Page images | turns Office files into pictures of the pages |
| Document knowledge | Hermes' `microsoft-office` scripts and instructions, adapted to teaching |

### Agent tools

A few general tools instead of many narrow ones, so that nothing the teacher wants is missing:

- list and search files in the allowed folders
- read a file: text, structure or pages as pictures
- run Python code in the closed workspace, with the Word and PowerPoint libraries
- look at the pages of a file as pictures
- save: create, change, rename or move files in the allowed folders. When it reworks old material, it
  creates a new file. It changes an existing file when the teacher asks for that. This is an
  instruction to the agent and not a lock, because the history keeps every version.
- web search, where the AI service offers it

### File service

1. When the agent opens a file, the service copies it into the workspace and remembers its checksum.
2. The agent's code changes only the copy.
3. All files of one answer are saved together. Before the first one is written, the service checks
   every file: is it unchanged, and does no program have it open? Lock files of Office and LibreOffice
   count as open.
4. If a file has changed, nothing is written. The agent receives the new version and applies its work
   again.
5. If a file is open, the chat asks the teacher to save and close it. The finished work waits. After
   that, the check in point 3 starts again, because the teacher may have saved changes.
6. The old versions and a record of the planned changes are stored safely first. Then the files are
   replaced one by one. A safe replacement needs a hidden temporary file in the folder for a moment. It is
   removed right after saving. After a crash, the app completes or reverses the change at the next start
   and removes that file.
7. The whole answer can be undone together. If the teacher has edited a file since then, that state
   is stored as a version first.
8. When a file differs from its last known version, the history gets the entry "edited outside the
   app".

Paths are checked after resolving links, so a link inside an allowed folder does not lead out of it.
The history is stored with the app's data, not in the teacher's folder.

## Order of work

### A. Prove the closed workspace

Two candidates, each tried on Windows, macOS and Linux in automated runs:

1. Pyodide in a separate process whose runtime grants no network and no file access. Files go in and
   out only through the app. The first runtime to try is Deno, which has such permissions built in.
2. Normal Python supplied with the app and locked in by the operating system: AppContainer on Windows,
   Seatbelt on macOS, Landlock on Linux, also where the system forbids user namespaces.

Both run the same checks:

- create, change and reopen a `.pptx` and a `.docx` with pictures, tables and formulas
- open, change and save a 60 MB presentation
- fail to read a file outside the workspace, open a network connection or start a program, also with
  code written to break out
- stop endless code and code that uses too much memory
- start without administrator rights, without anything else installed and without internet

The candidate that passes everything on all three systems is chosen. If both pass, Pyodide is chosen,
because it behaves the same everywhere. The result is recorded in the concept.

### B. File service

Built and tested without AI: same-file editing, a change during the work, a file that is open on each
system, two files of which one is open or changed, edits saved while finished work waits, undo of
several files, links that lead out, a crash at every point of saving.

### C. AI connections and agent loop

The code from Studio cannot do three things yet: return pictures from a tool, search the web and
accept long programs from the model. These are added. For Gemini, its own interface
(`generateContent`) is used for pictures from tools and for web search. Whether both work together with
the other tools is tried first with the real service.

Tested against a simulated AI service: long tasks, a lost connection, a reached limit, a stop in the
middle, continuing after a restart. Then with each real AI service: one task,
pictures from a tool, and web search.

### D. Documents and page images

Scripts and instructions from Hermes, with their licence. LibreOffice, or PowerPoint and Word on
Windows, turns Office files into PDF. The app then turns every PDF into page pictures with the Rust
library `hayro`, which Studio already uses. This also makes scans, `.odt` and `.ppsx` readable.
LibreOffice runs with its own temporary profile, so that it works while the teacher has it open.

Automated tests cover each file type, a scan, formulas, and LibreOffice that is already open. Teaching instructions: clear structure, little text on a slide, large
type, tasks that match the presentation, space for answers, solutions on request.

### E. Chat window and complete run

The plain window connects everything. Then the task from the goal is done from start to finish.

## Done when

- All four tasks work with ChatGPT and with Gemini on Linux, and on a real Windows computer.
- The agent continues in a file that the teacher has edited in between, and the edits are still there.
- Any earlier version can be restored, and no extra copies appear in the folder.
- The automated checks of A to D pass on all three systems.
- The author has judged a presentation and a worksheet from the physics folder as usable in class
  after small changes.

## Test material

The repository contains only material made for the tests. Real teaching material stays on the
developer's computer, and no class lists, exams or pupils' work are used. Nothing from schoolbooks or
colleagues is published.

## Project setup

Small from the start: type checks, linting, tests and builds on all three systems. Further checks are
added only when a real mistake shows that they are needed.
