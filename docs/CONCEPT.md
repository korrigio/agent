# Product concept

Status: 23 December 2026. Nothing is built yet. Items under "Still to settle" are open.

## Problem

Many teachers use AI only as a chat window in the browser. They upload files, copy text back and
start again without context the next time. General AI agent apps can work with local files, but their
many settings overwhelm people who are not technical.

## Product

A free, open-source desktop app for teachers at German secondary schools. The teacher opens a class,
starts a chat and says what they need. The agent works in the class folder and returns finished
files.

One chat can cover a whole lesson from the first idea to the last file. There are no fixed task
types and no start buttons to choose from.

Typical tasks:

- Plan a lesson about the globe: how to start, how to present it, then the presentation and a
  matching worksheet.
- Turn a folder of old material, including files from colleagues, into one coherent lesson.
- Find a good exam task or prepare a whole exam.
- Make a worksheet about the most common mistakes after an exam.

## Principles

1. **Quality first.** The results must be at least as good as those of a general agent such as
   Hermes. Otherwise teachers have no reason to use the app.
2. **Wide access, few limits.** The agent can do what the teacher can do in the app, and it can write
   and run its own code. Every feature is available to the agent from the start. A limit needs a
   concrete reason of safety or law.
3. **Limits on where, not on what.** The agent works only in the folders the teacher allows. The app
   enforces this technically. It is not just a request to the model.
4. **Every file change can be undone.** The agent may edit existing files. The app keeps a copy before
   every change.
5. **Simple.** A teacher can start without learning about models, profiles or context.
6. **The teacher is responsible for the content.** Pupils' work stays in folders the agent cannot
   open. Teachers know that pupils' data does not belong in lesson material, so the app does not
   search files for names. When an AI account is connected, the app says once that the content needed
   for a task, including web searches, goes to that service.

## Context and memory

The context is the core of the product. A chat loads the levels above it and nothing from other
classes.

| Level | Contains |
| --- | --- |
| Teacher | school type, style, templates |
| Subject | curriculum, schoolbook |
| Class and subject, for example "8b Geography" | short description, folder, exam dates, what has been covered |
| Teaching sequence (optional) | topic, goals, the lessons so far |
| Chat | one lesson or any other task |

The agent keeps this memory up to date. The teacher can read, change and delete all of it at any
time.

## First version

- Overview of all classes, each linked to a folder on the computer
- Chats for each class, with the context loaded automatically
- Creating and editing PowerPoint and Word files
- Reading PDF files, including scanned pages, which the AI reads as pictures
- Old formats such as `.doc` and `.ppt` where LibreOffice or Microsoft Office can convert them,
  otherwise a clear message
- Web search where the connected AI service supports it, without a second account. Otherwise the app
  says that web search is not available.
- Visible, editable memory
- Exam dates and a calendar
- Undo for every change to a file
- AI accounts: sign-in with ChatGPT or Grok, or Google Gemini with an API key. Paid accounts are the
  main case. The Grok sign-in is unofficial and may stop working, so an API key is the alternative.
  Gemini's free plan is offered with a clear note that it may not be enough for a whole lesson.
- When a limit or an error interrupts a task, the files and the progress stay and the chat can
  continue later
- One recommended model for each AI service, so that nobody has to choose
- German user interface
- Windows, macOS and Linux, on teachers' own computers

Later: school computers with restricted rights.

## Technology

| Part | Choice |
| --- | --- |
| App | Tauri 2 with Rust |
| Interface | React and TypeScript |
| Agent loop, AI connections, memory, file access | Rust |
| Documents and the agent's own code | Python in a closed workspace, supplied with the app |

**Why not Hermes as a base:** its size, its packaging and its many settings work against a simple
app. It would also need its own lock on files and network, and the existing Rust code for the AI
connections could not be used directly.

**Closed workspace.** The agent's code sees only the allowed folders, cannot reach the internet and
cannot start other programs on the computer. It runs separately from the interface.

**Changes to files.** The agent's code works on a copy of the files. The app then transfers all
changes of one answer together, so that they can also be undone together. Previous versions are
removed after a set period. If a file is open in Office or was
changed in the meantime, the app does not overwrite it and saves the result beside it.

**Text from outside.** Web pages and files can contain hidden instructions to the AI. The agent treats
their text as material, and the closed workspace limits what such instructions could do.

**Agent loop.** Much of Hermes' quality comes from how it handles long tasks, recovers from errors
and checks its own results. This part is written new, with Hermes as the model.

**Checking slides.** The agent looks at the finished pages and corrects them before it hands them
over. The app itself creates the page images, outside the closed workspace, with LibreOffice or
Microsoft Office if one is installed. Otherwise it offers LibreOffice as an optional download. Without
either, the app says that the layout was not checked visually.

## Building blocks

| Source | Planned use | Licence |
| --- | --- | --- |
| [ChessRiddle Studio](https://github.com/felixabeck/chessriddle-studio) | AI sign-in and connections, document reading, patterns for memory and calendar | GPL-3.0 |
| [Hermes Agent](https://github.com/NousResearch/hermes-agent) | the `microsoft-office` scripts and instructions, and the agent loop as a model | MIT |
| New | agent loop, closed workspace, classes and context, interface, teaching instructions and templates | GPL-3.0 |

The code for the AI connections is first copied and separated from the chess parts. Once step 1 of
the build order shows what this app needs from it, it becomes a shared library for both apps, so that
a change at a provider needs only one fix.

Copied code and model instructions keep their licence text and copyright notices. Some skills
distributed with Hermes have other licences, so each one is checked before use. The proprietary
`powerpoint` skill is not used. Changed GPL-3.0 files also carry a dated note that they were
modified. ChessRiddle Studio is itself a modified version of
[En Croissant](https://github.com/franciscoBSalgueiro/en-croissant), so its notices apply to any code
that comes from there.

## Build order

1. **Agent and closed workspace.** From a request in a plain chat window to a finished presentation
   and worksheet about the globe, with undo and the visual check. The closed workspace is proven on
   Windows, macOS and Linux first, because everything else depends on it.
2. **Classes, chats and visible memory.**
3. **Simple setup and installation.** From the download to the first chat without help.
4. **Exam dates and calendar.**
5. **Link to Korrigio.**

Development happens on Linux. Automated tests run on all three systems. Every release is also tried
on a real Windows computer, and the first public release on a real Mac as well.

## Link to Korrigio

[Korrigio](https://korrigio.de) could pass on a summary of the most common mistakes in an exam,
without names or pupils' work. Korrigio Agent turns it into a worksheet for the class. Until then,
the teacher describes the mistakes in the chat.

## Still to settle

- Which technique provides the closed workspace? Python in WebAssembly (Pyodide) has
  passed a first test on Linux. It is chosen only if the Word and PowerPoint libraries work on all
  three systems. The alternative is normal Python locked in by the operating system.
- Does web search work with every AI connection, including Gemini with an API key?
- How are the installers signed, so that Windows and macOS open them without a frightening message?
  This is settled before step 3.
