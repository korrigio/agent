# Korrigio Agent: project context

A free, open-source desktop app in which teachers prepare their teaching with an AI agent. Public repository
`korrigio/agent`, default branch `main`.

Read [docs/CONCEPT.md](docs/CONCEPT.md) before any work. It holds the product decisions. The plan for
the current step is in [docs/plans/](docs/plans/).

## Layout

| Path | What lives there |
| --- | --- |
| `docs/` | concept and plans |
| `workspace/` | the closed workspace: runs the agent's Python code in Deno and Pyodide; `office/` has its scripts and instructions for Office files |
| `converter/` | prepares the ONLYOFFICE converter that the app supplies to turn Office files into PDF |
| `speech/` | pins and prepares the libraries that recognise speech and speak, and pins the model and the voice that the teacher loads |
| `src-tauri/` | the app in Rust: the agent, its window, the file service, the AI connections, page pictures, starting the workspace |
| `src/` | the window in React; `bindings.ts` is generated from the Rust commands and is its only way to them |
| `notices/` | `Lizenzen.txt` with the licences of everything the app contains, and the script that writes it |
| `tasks/` | findings, decisions and build ledger |
| `scripts/findings.py` | vendored from agent-kit; refresh only with `kit sync .` |

## Rules of the product

- The teacher has many chats, and several work at the same time. A chat belongs to one class or, until the teacher chooses
  one, to none; then it reaches no folder, only files that the teacher adds to the chat, but the dates, to-dos and year plans of all classes and areas.
- What stays in the app and can be undone, the agent does at once and without asking. It asks only when it does not know what is meant.
- A chat is not tied to one lesson: it can be about a series, an exam, a worksheet, a correction or only an idea.
- Beside the classes there are areas ("Bereich") for the other tasks of a teacher. They have nothing that only teaching has, and neither knows anything of the other.
- A new lesson starts with its goal and concept, not with files. Having no material is the normal case. Slides are one
  of many possibilities, never the default.
- The agent gets wide access. Add a limit only for a concrete reason of safety or law.
- One current file per document. The agent continues in the file the teacher edited and never saves a
  second copy beside it. Every change can be undone.
- No scanning or warning about pupils' names or schoolbook pages. That is the teacher's responsibility. The app only says
  which folder is right wherever a new one is chosen, always in the words of `src/FolderAdvice.tsx`.
- ChatGPT and Gemini are the recommended AI services. Grok can be connected with a plan as well and is marked as experimental. Whoever knows about it can connect a model of their own, on their computer or any server; it is marked as experimental.
- The interface is German and must be understood without technical knowledge.

## Reuse before building

Much of what this app needs exists already. Before you plan or build a feature, search for that feature in these projects and
say in the plan or the closing note what you found and what you took. Reuse what fits, or use it as a reference; write it new
when it does not fit this app. The projects are only read, never changed from here. On a computer without these folders this
section does not apply.

| Project | Has, for example | Licence |
| --- | --- | --- |
| ChessRiddle Studio, `~/Projekte/chessfable`. Search the headings of `docs/coach.md`; it is too long to read whole. | chats, choice of models, pictures in the chat, voice input (`src-tauri/src/speech/capture.rs`), setup by talking, memory, calendar, all in Tauri and React | GPL-3.0, itself a fork of En Croissant |
| Korrigio, `~/Projekte/correction-app/frontend/web/` | formulas, page and PDF viewer, upload, settings (`src/`), colours (`DESIGN.md`), logo (`public/korrigio_logo_transparent.png`), icons (`lucide-react`) | not public |
| Hermes, `~/.hermes/hermes-agent`. Python and Electron, so mostly a reference. | agent loop, change of models, and in `apps/desktop/` document preview beside the chat, messages of the computer, search in chats | MIT; check the licence of each skill |

Korrigio's code is not public. Felix agreed on 2026-12-24 that small parts are published here, such as helper functions and
single components with what they need; they are then under this repository's licence. Take only what the feature needs, without
internal comments, addresses or secrets. Korrigio's server, its prompts, how it corrects and grades, and anything about its customers stay there. Ask Felix before
taking a larger part. The logo may be used in this app but is not under GPL-3.0; whoever adds it says so in `README.md`.

## Rules of the code

- The agent's code runs only through `workspace/start.mjs` or `src-tauri/src/workspace.rs`. Both use the
  arguments in `workspace/deno-arguments.json`. They are the security boundary: never add a permission to make
  something work. A new way out to be tested goes into `workspace/attempts.mjs`, which both tests use. Fetching, rendering and
  saving are done by the app outside the workspace.
- What comes back from the workspace is untrusted, including file names and sizes.
- What the model writes is untrusted as well (`src-tauri/src/agent/`). A wrong argument or a refusal is a result that it
  can correct; only what the teacher has to solve pauses the chat. A tool never takes an address from the model: it
  could carry the teacher's files to a stranger.
- Models and levels are the enums in `src-tauri/src/ai/mod.rs`; `src/models.ts` has their names and what helps after a
  refusal. What a model put out goes back only to exactly this model. Every other one gets the round from the app's own
  fields (`Round::items_for`), so nothing that is stored changes when the teacher changes the AI.
- A sign-in with the plan of the teacher is a `Session` (`src-tauri/src/ai/session.rs`) for ChatGPT and Grok, and both talk through `responses.rs`. In what they differ is data, `Provider` and `Dialect` in `chatgpt.rs` and
  `grok.rs`. Grok is used with the client id of its provider's own program, because there is none for other apps; never do this with a service that does not allow it, such as Google.
- The teacher's own model is one connection in `src-tauri/src/ai/own.rs`, for every server with the interface `chat/completions`: address, name, key and context length are together in the key store. There is no list of supported models:
  before it is stored, it has to read as much as the agent sends at least and to call a tool. How long a chat gets follows its context length (`Limits::room` in `src-tauri/src/agent/mod.rs`). The address comes only from the teacher.
- Whatever sends content to a service asks `useNotice` before. The app never changes the model or the service by itself.
- Every step of a chat is stored before the next one begins, and a call without a result is done again after a pause or a
  crash. So doing a tool twice must be harmless.
- The workspace is ended by closing the input of its guard (`src-tauri/src/child.rs`), never by killing the guard.
- What chats share is in `src-tauri/src/agent/shared.rs`, behind one lock that is only held for a moment, never while
  something is awaited. The window begins work and then only watches: a step is stored and told under the same lock.
- A message that the teacher sends while the agent works in the chat waits in `src-tauri/src/agent/next.rs`, not in the window, so that it goes out in every tab. `Working::end_or_go_on`
  decides under the shared lock whether the work ends or goes on with it: after an answer and after stopping it goes on, so stopping is also "Jetzt senden". After every other end, and when it
  cannot be stored, the message is marked as returned: it never goes out by itself any more, and the window takes it into the field with `take_next`.
- What the agent remembers between chats is in `src-tauri/src/agent/notes.rs`. A chat reads and changes only the notes above
  it. The agent never changes a note of the teacher, never brings back one that they deleted, and needs words of the teacher
  for each one. The notes go into every request, so their number and length stay limited. After a talk to get to know the
  teacher, it first shows all lines (`suggest_notes`) and stores them when the teacher has agreed (`store_notes`).
- What was said is stored a second time for the teacher's search, in the table `said` (`src-tauri/src/agent/search.rs`). The
  agent does not get this search. It looks only into the other chats of its own class or area, in `src-tauri/src/agent/earlier.rs`: into what was said there and which files were saved, never into
  results of tools or added files. What the teacher wrote in another chat never counts as words of the teacher in this one.
- The texts of the teacher's files are in `src-tauri/src/agent/texts.rs`, in a store of their own, `texts.db`, by the hash of the content. Everything in it can be made again: it is in no backup, a damaged one
  is deleted, and a change of how `report_for_search` in `workspace/office/read_text.py` reads needs a higher `READER`. Files are read only while the agent searches, in small runs, so that others get the memory in between. One search
  goes on for at most five minutes (`Limits::reading`), and one that is not finished says so first.
  A search asks only for the contents of the files that the folders of its class have at this moment, and says what it did not search.
- Every program that needs much memory waits for its share with `Agent::memory`: all chats together use at most 2 GB.
- Every operation on files names its class. Paths begin with the name of a folder of that class, also when it
  has only one (`src-tauri/src/files/classes.rs`).
- Every class and area has a folder. The teacher chooses one, or the app makes an empty one in "Korrigio Agent" in their documents (`Files::create_class_with_folder`), which never takes one that is there already.
  Both ways are offered by `FolderChoices` in `src/FolderAdvice.tsx`.
- An area is a row of `classes` with the kind `Area` (`ClassKind` in `src-tauri/src/files/classes.rs`), so in the code "class" stands for both. What only teaching has is refused for an area with `teaches`, in `check_class` or, without the
  calendar, `check_teaching`; a new command or tool for lessons does the same, and a tool goes into `NEED_TEACHING`. The window shows it only for the kind `class`; the words for both are in `src/classKind.ts`.
- What the agent is told everywhere is in `instructions.md`, only for classes in `class.md` and `teaching.md`, only for areas in `area.md`, only for chats without a class in `general.md`, together with those for classes.
- Two classes can have the same folder, or one a folder inside a folder of the other. With whom a folder is shared (`LinkedFolder::shared`) is calculated from the paths of all classes and never stored. What only one class
  needs goes to `Class::own_place`. Of another class the agent gets only the name, and only when they share something. An area is never a parallel class: it does not change where the exams of a class go. `History::last_change` offers no change that is older than one of the other class to the same file.
- Only `src-tauri/src/files/` touches the teacher's folders. Nothing there overwrites or deletes a content that is not
  in the history, except what the systems make again by themselves in an emptied folder (`disk::remove_left`). A file that
  only moves is not stored, so an entry in the history does not mean that its content is there (`Entry::restorable`). Every change of a file passes `disk::point()`, where the tests end the app and let the teacher
  interfere.
- The teacher's templates are in `src-tauri/src/agent/templates.rs`, in the store of the chats and for all classes. In a working folder they are added files. How a new
  document gets the look of an old one is in `workspace/office/template.py`: nothing old comes along unless the agent keeps it on purpose, and `save` there names what is left. A
  new kind of old content that can hide in a file is left out there, with a test.
- The language in which a document is checked is in `workspace/office/language.py`. `workspace/runner.mjs` calls it after the agent's program for every Word and PowerPoint file that is new or changed, and it sets
  German only in those that began as the empty document of `python-docx` or `python-pptx`. A template gets it in `template.py`, by its text. Other files of the teacher keep theirs.
- The solution of a sheet is the sheet itself, filled in by `workspace/office/solution.py`. Nothing on the sheet moves by that: an answer that does not fit is refused. The lines that it fills are
  made by its `add_lines`. A task is named by its whole text, so that an old answer is refused when the task has changed. Never accept a part of it. When there is a solution and how it reads is in `src-tauri/src/agent/teaching.md`.
- Curricula are in `src-tauri/src/agent/curricula.rs`, in the store of the chats, with the text of every page, which `workspace/office/curriculum.py` reads once when the teacher adds one. The
  agent gets them only through its two tools and never as a file: a tool uses the one that counts at this moment and limits what comes into the chat. Which one counts only the
  teacher says (`curricula_in_use`), never the app. How words are found in the pages is in `passages.rs`. No real curriculum is committed; the tests make theirs with
  `src-tauri/tests/documents/make_pdf.py`. The official pages are fixed in `src-tauri/src/window.rs`, and the types of schools in `src/schools.ts`.
- The page "Lehrplan" (`src/CurriculumPage.tsx`) has two states: what counts for the class, and the two steps to choose one. It shows the second one only when nothing counts, when the teacher
  wants another one, or while they are writing about one that does not count.
- The lists of the states are read in `src-tauri/src/official/`, only after a click of the teacher. Its `lists.rs` has their addresses and the only computers that are asked, also for redirects and
  documents. A state is added only after reading its `robots.txt` and its terms of use. A list is complete or refused, and what a page does not say never takes a document out (`fits.rs`). A plan that is
  web pages becomes parts with the state's own headings in `text.rs`, complete or refused as well, and has no `content` in the store. The window
  chooses by number and never gets an address of the list. The way by hand always stays. Tests have invented pages; `cargo test --lib real_sites -- --ignored --nocapture` asks the real ones, by hand only.
- Dates and holidays are in `src-tauri/src/calendar/` with a store of their own, `calendar.db`: without it the chats go on. Every change
  gives a date a new number, so an old number is refused and nobody overwrites what they have not seen. A chat sees and changes only
  the dates of its class, and one without a class all of them (`src-tauri/src/agent/events.rs`), with words of the teacher, and its change can be taken back as long as the
  date is as the agent left it. One call is done completely or not at all and undone as a whole. Days are texts like 2027-01-18 and times what the clock says: never calculate with a time zone there.
- What the teacher has to do ("Zu erledigen", in the code a to-do) is in `src-tauri/src/calendar/todos.rs`. As for dates, every change gives a new number. One with a lesson has the day that the lesson has when the list is read, which is
  no change of it; when the lesson is cancelled or gone, it stays with the last known day and says so. It is never ticked, moved or deleted by itself. One call of the agent (`src-tauri/src/agent/todos.rs`) is done completely or not
  at all and undone as a whole, and needs words of the teacher, also for a tick. In the window a page reads them once with
  `useTodos` (`src/Todos.tsx`). Never call one "Aufgabe" to the teacher: that is what pupils get.
- Lessons by hand are in `src-tauri/src/calendar/timetable.rs`: stored once with their weekday, and their days are calculated each time without the holidays and the dates of the kind `NoLessons`. Those of the
  timetable program are in `import.rs`: each single lesson is stored with a number that stays the same as long as it is the same lesson (`compare`). What is missing in an answer is
  cancelled only when the answer is complete and covers its day.
- What belongs to a lesson or an exam is in `src-tauri/src/calendar/prepared.rs`: the chats that prepare it, the files that the teacher has chosen, "Fertig" and the teacher's sentence about how it went. What is stored about a
  preparation counts only while its lesson is there and has the same class. A date gets a new number with every change, so what changes one calls `renumber`. Only the teacher
  writes these things. What the start page and the calendar get and what a request says of it is in `src-tauri/src/agent/upcoming.rs`; the sentences count as words of the teacher for notes, never for dates.
- A file that the teacher has chosen for a lesson is stored with the newest entry of the history at that time. `Files::follow` finds it after everything that the app has moved, undone or removed as a
  copy since then; nothing in the calendar changes when files move. The marks of the week and the month look at no files, so that they are there at once.
- Chats, files and the tick of a lesson look the same on the start page and in the calendar (`src/Prepared.tsx`). What the dialogs of a lesson and an exam share is in `src/Situation.tsx`.
- The link to the timetable is loaded only by `src-tauri/src/calendar/link.rs`, which logs only fixed words, checks every redirect and never leads from the internet into the teacher's
  own network. It is nowhere else than in the key store: not in a store, an error or the window. `ics.rs` reads the file; of the package `calcard` only the
  parser and the days of one single rule are right for our files. Of the texts in it only the title, names of classes and the room are kept, and only the room reaches the agent.
- What the agent gets about lessons is in `src-tauri/src/agent/lessons.rs`. The app counts, never the model, and says when the number is not complete.
- The holidays come from OpenHolidays, which learns only the state. What is read from a public service goes through
  `src-tauri/src/web.rs`; an answer that is wrong in one place replaces nothing.
- The plan of a class for its school year is in `src-tauri/src/calendar/year.rs`, in `calendar.db`: only the sequences with their numbers of lessons are stored, and `year_plan` calculates the days,
  the state and the balance each time from the lessons that are there. Never store a day or what is left over. Every change names the number of the plan that was seen. What the agent
  reads and changes and the Word file are in `src-tauri/src/agent/year.rs`; it stores at once, with words of the teacher. Undoing brings the plan from before back with its old number, so one number always stands for one content.
- What a chat reaches of dates, to-dos and plans is always its own class, or everything without one (`AgentCall` in `src-tauri/src/calendar/mod.rs`), never an argument of the model. To what a date or a to-do belongs the model says by a name, which only
  `src-tauri/src/agent/reach.rs` reads: a missing or unclear one is refused. Files, memory, curricula and remarks of a class never reach a chat without one. What it is told is in `general.md`.
- What the agent did with one call to dates, to-dos or a plan is in `src-tauri/src/calendar/changes.rs`, in a table for each kind with lists of whole things. A new kind needs its table there, so that it goes with its chat and with every class that it names.
- The school year of all is `src/WholeYear.tsx`, the third view of the calendar. The core gives only the plans and the holidays (`Calendar::whole_year`), and dates and to-dos are those that the page has anyway. A row is a
  picture for the mouse, and everything in it also stands in words below. What it shares with the band of one class is in `src/yearPlaces.tsx`. Hidden rows are in the settings.
- The page of the plan is `src/YearPage.tsx`. Its band (`src/YearBand.tsx`) is only for the eye: whatever it shows also stands in words in the list below. A button that begins a chat with a
  fixed message is a `BeginChat` (`src/BeginTalk.tsx`), and the question before a file is replaced is a `ReplaceQuestion`.
- What the agent only shows at first and does after the teacher agreed goes through `src-tauri/src/agent/proposal.rs`: the
  agreement is in words that the teacher wrote after it.
- Tidying (`src-tauri/src/agent/tidy.rs`) is a plan that the teacher sees and that waits in the file service.
- Secrets, those of the AI accounts and the link to the timetable, are only in the system's key store (`src-tauri/src/key_store.rs`), whose errors are logged only by
  their kind. A connection to it that failed is never kept, and on Linux a new one is tried once at once. What an AI service says is logged only through `ai/http.rs`, which removes the secrets of the request.
- `workspace/runtime-lock.json` pins every file of the Python runtime with its hash, `converter/lock.json` every
  download for the converter.
- Every program that works on a document runs through `pages::run` in `src-tauri/src/pages/limited.rs`, which ends it when
  it takes too long or too much memory. The task for the converter forbids it to use the network: a linked picture
  would otherwise be a way out of the closed workspace.
- When a chat has ended, `src-tauri/src/agent/news.rs` decides whether the teacher learns it, and `src-tauri/src/messages.rs` shows it
  as a message of the computer. A message never has anything of the content. The teacher has seen a chat only when the window was in
  front (`src/Conversation.tsx`).
- What the teacher sets is in `src-tauri/src/settings.rs`. Every field there has a default, so that the file of an older
  version still counts; the window shows them in `src/SettingsPage.tsx`.
- Where the teacher is in a chat is in `src/Transcript.tsx` and `src/readingPosition.ts`: at the end, which goes along, or at a line, which stays where it is
  whatever changes. Nothing else scrolls a chat. Every message and list of steps has its place in `data-item`, and a running answer the one that it will have when it is finished.
- What the teacher looks at beside a chat is in `src-tauri/src/agent/show.rs`; it uses little of the shared memory, so that
  the agent does not wait. The PDFs from which pages are drawn are kept in `src-tauri/src/pages/kept.rs` until the app is
  started again. The window asks every second whether the shown file has changed (`src/DocumentView.tsx`).
- A place that the teacher marks (`src-tauri/src/agent/places.rs`) is stored with their message in thousandths of the page. The
  picture for the model is made when the work begins, from the version that the teacher saw. In `Message::Teacher` only
  `text` counts as words of the teacher; what the app adds is in `note`.
- Photos and files that the teacher adds (`src-tauri/src/agent/added.rs`) come in through `src-tauri/src/intake.rs`, which keeps
  their paths to itself: the window only gets numbers, names and previews. They wait in the memory until the message is sent. Then
  they are in the working folder below `Angehängt/` with the mark `added`, and no program of the agent changes them. Pictures are
  made upright and smaller in `src-tauri/src/photo.rs`.
- Something of one class reaches another one only through `src-tauri/src/agent/handover.rs` and by taking over the plan of a school year (`YearChange::TakeOver`). The first one goes after the teacher's own click
  (`src/HandOver.tsx`): the files that they chose, as added files, and a summary that they see and can change. The request for the summary has only what was
  said in the chat, never notes, dates, results of tools or contents of files. The model gets it in the `note` of the first message, so it does not count as words of the
  teacher. Until it is sent it waits in `src/useHandovers.ts`; whatever goes unsent gives its files back with `forget`.
- A lesson for a colleague goes the same way with a file in the middle (`src-tauri/src/agent/lesson.rs`, `src/PassOn.tsx`, `src/OpenLesson.tsx`). In the ZIP is only what the teacher has seen
  before saving. `workspace/office/nameless.py` takes the names of authors out of the copies; a kind of file that it does not know is refused, and a new kind needs its place there with a test. The
  file of a colleague is untrusted, complete or refused, and its title and summary never count as words of the teacher. What an older app would not understand needs a higher `FORMAT`.
- What an answer is for other programs when the teacher copies it is made in `src/copyAnswer.ts` from what the window shows, and for its formulas in
  `src/copyFormula.ts`: an equation in the form in which Office copies one, in a comment, and beside it readable text for every other program. `src-tauri/src/copying.rs`
  puts it on the clipboard, because WebKit would remove the comment.
- Speaking instead of typing is in `src-tauri/src/speech/`. The recording is only in the memory and never in a file, a log
  or a core dump (`keep_out_of_dumps` in `speech/program.rs`).
  The app starts itself a second time to write it down (`speech/writer.rs`), while the teacher still speaks, and waits for the
  memory with `memory_to_write_down`. What this program and the one that speaks have in common is in `speech/program.rs`. Only `speech/model.rs` loads something large from the internet: with the address, the size
  and the hash in `speech/lock.json`. The text only goes into the message field, never to the agent by itself (`src/useSpeech.ts`).
- Reading answers aloud is in `src-tauri/src/speech/` as well: `speaker.rs` makes the sound of all sentences in a program of its own, `reading.rs` plays it. There is one reading for
  all chats (`src/useReading.ts`), which sends its commands one after the other. `src/speakAnswer.ts` and `src/spokenFormula.ts` make from the shown answer what is said, with the place of each
  sentence in the page. How the voice reads something can be heard only with the voice itself. A reading never goes on where its buttons cannot be seen.
- A backup and its way back are in `src-tauri/src/backup/`. What is in it is a fixed list there (`PLACES`, `archive::kind`): a new store or
  folder of the app needs its place in it (only `texts.db` has none on purpose), its check in `prepare.rs` and a higher `archive::FORMAT`, and secrets never get one. All stores are copied while
  the file service, the chats and the calendar are held, in this order. The file is untrusted: only rows come out of its databases, and every path is checked
  (`src-tauri/src/files/copied.rs`). The states change places only at the start of the app and only by renaming (`exchange.rs`).
- A folder that is somewhere else is found again with `Files::find_folder` (`src-tauri/src/files/moved.rs`), which changes only the app's notes about paths. Paths of
  another system are only text there.
- PDFs of documents are in `src-tauri/src/files/pdfs.rs` and `src-tauri/src/agent/pdfs.rs`. A content is a PDF of the app because its hash is in the
  table `pdfs`, wherever the file is; every other PDF is only replaced when the teacher has said so in the window, for exactly this version, and never by
  the agent. A PDF that leaves the app goes through `Pdf::content`, which takes the converter's own file name out of it. The PDF beside a document never keeps
  anybody from the document.
- What the agent changed is compared page by page by what the pages look like (`src-tauri/src/pages/compare.rs`). The window
  undoes a change from there only when it is the last one in the class.
- Only the kinds of files in `DOCUMENTS` (`src-tauri/src/window.rs`) are opened in their program; every other file is shown in its folder. The window gets the list as
  `DOCUMENT_ENDINGS`, so that a button to open a file says which of the two it does (`OpenButton` in `src/Files.tsx`).
- Files that are dropped on the window reach a page through `src/useDrops.ts`, one page at a time.
- New versions are found and installed in `src-tauri/src/updates.rs`: only after a click of the teacher, and while no chat works and no file is being saved. What is new in one comes from `CHANGELOG.md` through `latest.json`, which is not signed: it is only shown, without links. The key that signs them is outside
  the repository; an app that is installed accepts no other one, so it must never be lost or changed. `.github/workflows/release.yml` builds, signs and publishes a version, see `docs/RELEASE.md`.
- What the app is, where content goes and whom the app contacts is told to the teacher in `src/AboutApp.tsx`. Each sentence there has to be true in the code: a change that
  sends something else, or to somebody else, changes the page in the same commit (`CONTACTS`).
- The message to Felix is in `src-tauri/src/feedback.rs` and `src/Feedback.tsx`. Only what stands in the panel, the version and the system go along, and nothing of it
  gets into a log. The key of a message comes from its content, so a second try after a lost answer stores nothing twice. The picture of the window is made by the
  web view itself (`src-tauri/src/snapshot.rs`), because a page that draws itself loses the pages of documents in WebKit.
- The agent can suggest one message to Felix in each chat (`src-tauri/src/agent/report.rs`, `src/SuggestedFeedback.tsx`). Only a click of the teacher sends it, and exactly the text that is stored in the chat and
  that they can read there. The app adds only facts without names, files or results of tools. The card stands below the finished answer.
- What lies over a page to be filled in is a `Dialog` (`src/Dialog.tsx`). The question before something is deleted is a `DeleteQuestion`.
- A list to choose from is a `ListMenu` (`src/ListMenu.tsx`), which `ClassMenu` uses as well. A list of things to do is an `ActionMenu`. In the window everything about days is in
  `src/days.ts`.
- What is open is in tabs. `src/tabs.ts` has the rules as pure functions, `src/useTabs.ts` the state and the keys, `src/TabRow.tsx` the row. Only the page of the open tab is mounted. So what a
  chat has to keep lies outside of it, by the place of its message (`drafts`, `attached`, `marks`, `choices`, `useUnsent.ts`) or by tab (the panel with the files, the place in a document). The pages in `KEPT` in
  `src/App.tsx` stay hidden instead, without effects except insertion effects. What a page begins and finishes later names its tab (`row.begin`), because the teacher can be in another one. The settings store the
  tabs only after those of the last time are back. The pages of all classes (memory, curriculum, school year) share one tab; one in which something would be lost
  keeps its own. Every form there, and every action that is
  not a `useAction`, says so itself with `useUnfinished`.
- The row is also the title bar (`src-tauri/src/title_row.rs`): Tauri moves the window at `data-tauri-drag-region`, and `src-tauri/capabilities/main.json` allows only that. Everything else goes
  through the app's own commands, as always. On macOS the app has its own menu bar, because the usual one closes the window with Cmd+W.
- The bar on the left is the same on every page (`src/Bar.tsx`); `src/App.tsx` decides which page stands beside it. The teacher can hide it (`barHidden` in the settings). So whatever only the bar says needs another place
  meanwhile: a problem in `BarProblems`, something new in `newsInBar`. A chat
  and a new one use the same message field (`src/MessageField.tsx`).
- The colour of a class is stored with it (`Colour` in `src-tauri/src/files/classes.rs`). It is shown only as a `ClassDot` (`src/ClassDot.tsx`), which gets the colours from the context
  `ClassColours`, never without the name of the class: beside it, or in the calendar and in a tab in the name of the button. The app gives a class one that no other class has, as long as there is one, and the teacher can choose any.
- Colours are only the variables at the top of `src/style.css`, which come from Korrigio's website; icons are from Lucide. A button that is
  only an icon is an `IconButton`, which shows its name with the mouse and the keyboard (`src/useTip.tsx`). The frame around what the keyboard is on always takes its colour from
  `--ring`, which disappears after the mouse was used (`src/watchMouse.ts`). In a list, what is under the mouse has `--hover` and what is open `--tint`.
- When the app contains something new or another version, run `python3 notices/generate.py`; `deno task test` fails until
  then. What a package contains without naming it belongs in `notices/inside.json`. The script stops when an entry there
  is for another version.
- Code copied from ChessRiddle Studio (GPL-3.0) or Hermes (MIT) keeps its copyright and licence notice.
  Changed GPL-3.0 files carry a dated note.
- Everything here is public. Never commit pupils' data, schoolbook content, other people's teaching
  material, names of private persons or credentials.

## Commands

`pnpm install` also installs the pinned Deno, which the app supplies as well. On Felix's machine run Deno
without `NODE_OPTIONS`, whose preload it refuses:

```bash
pnpm install
env -u NODE_OPTIONS pnpm exec deno task runtime
env -u NODE_OPTIONS pnpm exec deno task converter
env -u NODE_OPTIONS pnpm exec deno task speech
python3 notices/generate.py
env -u NODE_OPTIONS pnpm exec deno task check
env -u NODE_OPTIONS pnpm exec deno task test
pnpm typecheck
pnpm test
pnpm build
cargo test
cargo test --test speech -- --ignored
cargo test --test snapshot -- --ignored
pnpm tauri dev
pnpm tauri build
```

`deno task runtime`, `deno task converter` and `deno task speech` prepare what the app contains and `pnpm build` the window that
the Rust code contains, so all come before `cargo`, which runs in `src-tauri/`. On Linux it needs `libasound2-dev` for the
microphone. The tests for speech load 790 MB the first time, and the one for the picture of the window opens a window for a moment. A changed command makes `cargo test` fail once and write
`src/bindings.ts` again.

## Workflow

Complete changes through `.claude/skills/push/SKILL.md`: review of the staged diff before every commit,
then checks, push and installing it on Felix's computer with `scripts/install-local.sh`. A release only on his word. `tasks/findings.md` is the work queue. New checks are added only when a real
mistake shows that they are needed.
