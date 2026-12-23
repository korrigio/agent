# Step 1: agent and closed workspace

Plan for the first step of the build order in [CONCEPT.md](../CONCEPT.md). Status: 23 December 2026,
parts A to D are done, the teaching instructions in a first version, and the chat window of part E.

## Goal

In a plain chat window, a teacher does four tasks. The first one is the normal case and starts with an
empty folder. Tasks 2 and 3 use a folder about electric and magnetic fields:

1. "I have finished chapter 1.7 in mathematics and want to do 1.8 next week. What do you recommend?" The
   agent asks for the topic and the goal, finds the curriculum and further information
   through web search, suggests different
   concepts and discusses them. After the teacher's decision it creates a presentation and a
   worksheet with its own diagrams, checks the pages and corrects them.
2. "Finish section 1.4 in my presentation." The agent continues in the existing file. The teacher
   edits it in PowerPoint, asks for another change, and the agent builds on those edits.
3. "What could be better in this lesson?" The agent looks at the goal and the concept first, and only
   then at the slides: small pasted text, crowded pages, unfinished sections. It may suggest a
   completely different lesson. What the teacher decides on becomes a new file. The old one stays as it is.

Task 4 uses a second folder about mechanics, with about 400 files from many sources:

4. "Help me plan a coherent lesson about acceleration, with a worksheet and a solution." The agent has to
   find the right pieces, notice copies and near-copies, and leave out what does not fit.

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
- Formulas in new files are real, editable formulas. Diagrams are drawn by code, taken from the
  teacher's own files or fetched as pictures with a free licence.
- The agent keeps the teacher's structure, numbering, names and marks. It does not copy weaknesses:
  existing files are material to improve, not a standard for quality.
- An empty or sparse slide can be intended. When the agent edits an existing presentation, it asks
  before it removes or fills one.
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
- fetch a picture with a free licence from the web. The app downloads it into the workspace, because the
  agent's code has no internet access, and the source is named in the document. The pictures come from Wikimedia
  Commons, which says for every one what its licence is. The agent cannot name any other address: hidden instructions
  in a file could use it to send the teacher's files to a stranger.

### File service

1. When the agent opens a file, the service copies it into the workspace and remembers its checksum.
2. The agent's code changes only the copy.
3. All files of one answer are saved together. Before the first one is written, the service checks
   every file: is it unchanged, and does no program have it open? Lock files of Office and LibreOffice
   count as open. For a new or moved file, it checks that the name is still free.
4. If a file has changed, nothing is written. The agent receives the new version and applies its work
   again.
5. If a file is open, the chat asks the teacher to save and close it. The finished work waits. After
   that, the check in point 3 starts again, because the teacher may have saved changes.
6. The old versions, the finished new files and a record of the planned changes are stored safely first. Then the files are
   replaced one by one. A safe replacement needs a hidden temporary file in the folder for a moment. It is
   removed right after saving. After a crash, the app completes or reverses the change at the next start
   and removes that file.
7. The whole answer can be undone together. If the teacher has edited a file since then, that state
   is stored as a version first.
8. When the app starts, and whenever it lists, opens or saves a file, it compares the file with the last
   known version. If they differ, the history gets the entry "edited outside the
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

**Result.** Pyodide in Deno 2.9.10 is chosen. The code and its tests are in `workspace/`. The second
candidate was not built, because the first one passes and behaves the same everywhere. Not yet tested: a
computer that is really offline and a Windows user without administrator rights. Both belong to the
complete run.

### How the rest is worked on

The remaining parts are entries in `tasks/findings.md`, one session each, in this order: app window and
structure, file service, AI connections, page images, agent. The lesson planning and the complete run
follow in sessions with the author, who judges the lessons.
This order applies, not the order of the letters below. What needs a real AI account is tried in the
lesson planning session, because only the author can sign in.

### B. File service

Built and tested without AI: same-file editing, a change during the work, a file that is open on each
system, two files of which one is open or changed, edits saved while finished work waits, undo of
several files, links that lead out, a crash at every point of saving.

### C. AI connections and agent loop

The code from Studio cannot do three things yet: return pictures from a tool, search the web and
accept long programs from the model. These are added. For Gemini, its own interface
(`generateContent`) replaces the OpenAI-compatible one completely. Whether pictures from tools, web
search and the other tools work together is shown by the test with the real service. If web search does not
work beside the other tools, it runs as a separate request.

**Result for the connections.** They are in `src-tauri/src/ai/` and tested against simulated services. According to
Google's documentation, web search and the app's own tools work together in one request (a preview for Gemini 3 and 4), so there
is no separate search request. The models are `gpt-6.2-sol` and `gemini-4-neon`. The Gemini model and Google's search
need a Google account with billing. A key without billing uses `gemini-helium` without web search. Nothing has been tried with a real account yet.

**Result for the agent loop.** It is in `src-tauri/src/agent/`. Every step is stored before the next one, so a chat goes on
after a stop, a limit or a crash. Each chat has a working folder that mirrors the teacher's folder. The app itself makes sure
that the agent has looked at every page it made or changed before a document is saved. A chat belongs to a folder and stays
with the service it began with.

A long chat is shortened without losing the goal, a decision or the state of a file: what the teacher wrote and what the agent
answered stays word for word. Only the work in between goes, the calls of tools with their results and pictures. In its
place come notes that the model writes for itself, and the state of the files, which the app takes from its own store.

Tested against a simulated AI service: long tasks, a lost connection, a reached limit, a stop in the
middle, continuing after a restart. Later, in the lesson planning session, with each real AI service: one task,
pictures from a tool, and web search.

### D. Documents and page images

Scripts and instructions from Hermes, with their licence. The converter from ONLYOFFICE turns
Office files into PDF. The first task here is to supply it with the app on all three systems, with its
list of fonts. If that fails, the app uses LibreOffice if it is installed on the teacher's
computer. On Windows it can also use an installed PowerPoint and Word. The app then turns every PDF into page pictures with the Rust
library `hayro`, which Studio already uses. This also makes scans, `.odt` and `.ppsx` readable.
Free fonts with the same or similar widths replace missing Microsoft fonts, including Calibri Light, for
ONLYOFFICE and LibreOffice. Without that, titles wrap and pages shift. If LibreOffice is used, it runs with its
own temporary profile, so that it works while the teacher has it open.

**Result for the page images.** They are in `src-tauri/src/pages/`, the converter in `converter/`. The programs of ONLYOFFICE
Document Builder 10.0.5 are used on all three systems. Their code is unchanged; on
macOS they get new signatures, because the original ones are valid only for the complete frameworks. Needed are `x2t` with all its libraries, the parts for
text and slides, the fonts and the dictionaries: 220 MB on Linux, 181 MB on Windows and 173 MB on macOS, unpacked. The converter makes
the list of fonts itself at the first use, in less than a second on the development computer. It fetched linked pictures from the web; this is
switched off, because it would have been a way out of the closed workspace. Where a linked picture is missing, it draws a black box.
Of 24 Word files from the physics folder that have a PDF from Word beside them, 23 have the same number of pages, and one has a
page more. Microsoft Office is not used: it could not be tested, and the difference is small. The comparison with Word is not part of
the automated tests, because no system there has Word; it is repeated in the complete run.

Automated tests cover each file type, a scan, formulas, a missing
font, and page counts that page breaks make certain. Teaching instructions: clear structure, little text on a slide, large
type, tasks that match the presentation, space for answers, solutions on request.

**Result for the teaching instructions.** The first version is in `src-tauri/src/agent/teaching.md`: what a chat can be about,
how a lesson and a series are planned, the sources, tasks and solutions. It is always sent, because the agent needs it before
its first answer. What matters only while a document is made is in `workspace/office/` and is read before the first
file. No real AI service has worked with it yet.

### E. Chat window and complete run

The plain window connects everything. Then all four tasks from the goal are done from start to
finish.

## Done when

- All four tasks work with ChatGPT and with Gemini on Linux, and on a real Windows computer.
- The agent continues in a file that the teacher has edited in between, and the edits are still there.
- Any earlier version can be restored, and no extra copies appear in the folder.
- The automated checks of A to D pass on all three systems.
- Task 1 leads to a complete lesson without any file from the teacher, and its facts and solutions are
  correct.
- For a new lesson, the agent discusses goal and concept before it creates files. For a small
  correction, it does not.
- The author has judged a presentation and a worksheet from the physics folder as usable in class
  after small changes.

## Test material

The repository contains only material made for the tests. Real teaching material stays out of
the repository. Tests with an AI service use copies of the folders from which schoolbook content has
been removed, and no class lists, exams or pupils' work. Nothing from schoolbooks or
colleagues is published.

## Project setup

Every commit is checked by an independent review before it is made, as in the author's other projects.
The instructions for this and for pushing are the first thing added with the code.

The automated checks stay small from the start: type checks, linting, tests and builds on all three systems. Further checks are
added only when a real mistake shows that they are needed.
