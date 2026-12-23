# Product concept

Status: 23 December 2026. Items under "Open questions" are not decided.

## Problem

Many teachers use AI only as a chat window in the browser. They upload files, copy text back and
start again without context the next time. General AI agent apps can work with local files, but their
many settings overwhelm people who are not technical.

## Product

A desktop app for teachers at German secondary schools. The teacher hands over a task, the agent
works on it independently and returns finished files.

Typical task: "Turn this folder of old material into one coherent presentation with a matching
worksheet."

## Principles

1. **Simple first.** A teacher can start without learning about models, profiles or context.
2. **Independent within clear limits.** Inside the allowed folders, the agent works without asking at
   every step.
3. **Originals stay safe.** Results are saved as new files. Originals are never overwritten.
4. **The folder limit is technical, not a request to the model.** The agent only gets the file actions
   the app provides. It has no general command line.
5. **Pupils' work is separate.** The agent cannot open that area. This alone does not catch pupils'
   data that a teacher keeps in an allowed folder (see "Open questions").
6. **Honest about data.** The content needed for a task goes to the AI service the teacher connects,
   and the app says so.

## Context

The context is the core of the product. A session loads the levels above it and nothing from other
classes.

| Level | Contains |
| --- | --- |
| Teacher | school type, style, templates |
| Subject | curriculum, schoolbook |
| Class | short description, folder, exam dates, what has been covered so far |
| Session | one task |

After a session, the app updates what the class has covered, so the next session can continue there.

## First version

- Overview of all classes, each linked to a folder on the computer
- Chat for each class, with the context loaded automatically
- Creating and reworking PowerPoint presentations and Word worksheets
- Calendar with exam dates
- Allowed folders, and the separate area for pupils' work that the agent cannot open
- Connecting an AI account, with a simple model choice
- German user interface

## Building blocks

| Source | Planned use | Licence |
| --- | --- | --- |
| [ChessRiddle Studio](https://github.com/felixabeck/chessriddle-studio) | AI sign-in, chat, profile, calendar, file access | GPL-3.0 |
| [Hermes Agent](https://github.com/NousResearch/hermes-agent) | tools and model instructions for PowerPoint and Word files | MIT |
| New | classes and context, interface, protected area, teaching instructions and templates | GPL-3.0 |

Copied code and model instructions keep their licence text and copyright notices. Changed GPL-3.0
files also carry a dated note that they were modified. ChessRiddle Studio is itself a modified
version of [En Croissant](https://github.com/franciscoBSalgueiro/en-croissant), so its notices apply
to any code that comes from there.

Hermes Agent as a whole is not forked. It is much larger than this app needs, and its general command
access does not fit principle 4.

## First step

Test the document tools before building the interface: run them on real teaching material and let an
experienced teacher judge the results. This shows how much teaching knowledge the instructions and
templates have to add. The test material stays outside this repository.

## Open questions

- How are the document scripts packaged, so that teachers do not have to install Python?
- How does the agent check finished slides visually without a separate LibreOffice installation?
- How is the app installed on school computers with restricted rights?
- Which AI connections are offered at release, and under which provider terms?
- How does the app keep pupils' data out if it appears inside an allowed folder?
- Could a finished exam and its marking scheme later be handed over to Korrigio?
