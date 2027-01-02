# Product concept

Status: 30 December 2026. The closed workspace, the app's window with the overview of the classes, the file service with
history and undo, the connections to ChatGPT and Gemini, the page images, the agent with its tools, many chats at the same
time, the visible memory, templates of the teacher, the calendar with dates, holidays and the timetable, the list of what the teacher has to do, and the backup with its way to another computer exist, and the agent can tidy the folders of a class and
interview the teacher to fill the memory. A lesson can be taken along into another class or given to a colleague as one file, and each class can have its curriculum and a plan for its school year. Beside the classes there are areas for the other tasks of a teacher. On 24 December Felix began the first test with real accounts: ChatGPT and Gemini's free
plan both read his material and suggested ideas for a lesson. A file made with a real account has not been judged yet. The sections
"The window" and "Wording" and what is marked with "(planned)" were decided on that day. `tasks/findings.md` says which of it is
built. Items under "Still to settle" are open.

## Problem

Many teachers use AI only as a chat window in the browser. They upload files, copy text back and
start again without context the next time. General AI agent apps can work with local files, but their
many settings overwhelm people who are not technical.

## Product

A free, open-source desktop app for teachers at German secondary schools. It is the place where the
teacher thinks their teaching through: they discuss the goal and the idea with the agent, decide on a
concept, and the agent then creates the files in the class folder, if any are needed.

A chat is not tied to one lesson. It can be about a lesson from the first idea to the last file, a series of
lessons or a whole chapter in the book, an exam, a single worksheet, a small correction, or only a topic
that the teacher wants to discuss. The agent finds out from the first message what it is about. There
are no fixed task types and no start buttons to choose from.

Typical tasks:

- Plan a lesson about the globe: how to start, what the pupils do, then the material for it, for example a
  game with a worksheet.
- Plan a whole chapter: goals, order and number of lessons, practice and the exam.
- Talk about a topic, without any file.
- Turn a folder of old material, including files from colleagues, into one coherent lesson.
- Find a good exam task or prepare a whole exam.
- Make a worksheet about the most common mistakes after an exam.
- Write a letter to parents, plan an information evening or continue the career guidance of last year, see "Areas beside the classes".

## Planning a lesson

For every new lesson, the first question is not how to improve the old slides. It is: **What is the
main goal of this lesson, and what is the best way to reach it?**

1. **Goal.** The agent asks what the pupils should understand or be able to do at the end. It uses what
   it already knows about the class and does not ask for it again.
2. **Ideas.** It suggests a few clearly different ways to reach the goal, including more creative ones
   and ones that do not use the old material. It says openly when the old concept is weak.
3. **Decision.** The teacher discusses, changes and decides. A completely new concept is as welcome as
   the old one.
4. **Files.** Only then does the agent create what the concept needs, and nothing else.

**A lesson is not a presentation.** Its centre can be a worksheet, a game, a story, a cartoon, an experiment, a
discussion or stations. The ideas differ in method and material. Slides can accompany a lesson, but
they do not have to guide through it. The agent suggests them only where they help and never adds a
presentation that nobody asked for or decided on.

**A series or a chapter gets an overview first:** the goals, the order and number of lessons, and where practice and
exams belong. Its lessons are worked out one by one, when the teacher wants that. All series of a class together are its
plan for the school year, see "The school year of a class".

**The normal case is that there is no material.** New teachers, a new subject or a new curriculum mean
starting with nothing. The agent therefore plans and creates a complete lesson on its own: from what
the teacher says, from its own knowledge, from the curriculum and from web search. It draws diagrams
itself or uses pictures with a free licence and names the source. Old material is an extra. It can
help, but it does not have to be used, and it does not decide what the lesson looks like.

A typical start: "I have finished chapter 1.7 and want to do 1.8 next week. What do you recommend?"

**A new sheet with tasks and a new exam come with their solution**, without a question before. It is a file of its own: the sheet itself, filled in where the pupils write, in a colour
of its own, so that the teacher sees at a glance what is expected and where. What only the teacher needs stands after it under "Hinweise zur Besprechung". When a task changes, its solution changes with
it. Whoever wants no solutions says so once in a chat, and the agent remembers it. Before it saves a sheet, the agent looks at it once as a pupil who sees nothing else.

**An exam** has the points for each step in its solution, and the agent offers two groups of the same difficulty, each with a solution of its own. Before it saves, it calculates that the points of the tasks, the sheet and the solutions agree, and it compares the time that the tasks need
with the time that the class has.

Small tasks, such as correcting a mistake or making a worksheet easier, are done directly. An exam, a single
worksheet or a discussion does not need a lesson plan either. If the
teacher already has a clear concept or wants to go straight to the files, the agent follows that.

## Schoolbook and curriculum

**Curriculum.** It is often the most important source. It says what has to be taught, and its website
often offers worksheets, tasks and concepts that the agent can use or build on. No curriculum is supplied with the app: it comes from the
official page of the state, on the page "Lehrplan" of the class. As long as one counts for the class, this page shows only
that one, so that the teacher sees that nothing is left to do. The way to another one is one click away.

- **The app finds it itself** for thirteen states, all but Bremen, Saarland and Thuringia. After a click it reads the official list and shows the documents that fit school type, year
  and subject, with what the state writes beside them. An old and a new one both appear, and the teacher takes the one that counts. Everything else in
  the list is one click away. A second click loads the document, whose source is named and linked. A list that is not as the app knows it is
  refused as a whole. Bavaria and Baden-Württemberg have the text as web pages: the app loads all pages of a plan, at the pace that the site wants, and
  keeps their text. In Bavaria that is one year of a subject. Versions that are only there as PDFs that programs may not load are named, and the teacher adds
  them by hand. The addresses are fixed in the app, so a corrected one comes with a new version. The app keeps to the rules of each site for programs.
- **By hand it works for every state**, also when a site has changed, in two steps: a button opens the official page of the teacher's state in the browser, and the document from there is chosen or dropped into the
  window. A PDF is best; Word and text files work too. The state is the one that is chosen for the holidays. A class also gets a school type, a year and a
  subject there, each only if the teacher wants.
- **The app keeps a copy** with its title, state, school type, subject and the day. It belongs to no class: 8a and 8b use the same one. Up to 20 fit, each with
  up to 50 MB and 1,000 pages.
- **Only the teacher says which one counts,** one for lower and one for upper secondary. Which of the two it is follows from the year of the class;
  the app asks only when there is no year or it is year 10, which belongs to the upper level in some states. What counts for the class stands above and only the others are listed below. Each one says in which other classes it counts. Several states have an old and a new curriculum at the same time,
  by the year of the pupils, so the app never takes the newest by itself, and replacing one in a class changes no other class. From July on the class shows one line
  that asks whether year and curriculum are still right in the new school year, until the teacher answers it.
- **The agent looks up what it needs** and never takes the whole document into the chat. It finds a section by the table of contents or by words, reads the
  pages, and names the section and the page. A text from web pages has the headings of the state instead of pages, and the agent names those. The chat says in one line what was read. When pages are only pictures, it looks at them, but cannot
  search in them.
- **Without a curriculum** everything works as before. The agent says whether it relies on web search or on what it knows, and mentions once in each class that a curriculum can be
  added.

**Schoolbook.** Most teachers follow a book, so the agent has to know where the class is: title,
chapter, topic and page numbers. The teacher can say in their own words how the book introduces a
topic. The agent plans to fit it and refers to the pages and tasks the teacher
names.

The app does not offer to photograph or upload book pages. The publishers say that content from
schoolbooks must not be loaded into AI applications, not even typed in, and that the copying contract
with the German states does not cover it. A 2026 presentation on the education site of
Rhineland-Palatinate calls the question legally unsettled. The app enforces nothing here:
a teacher who adds book pages can do so like with any other file, on their own responsibility.

For a figure from the book, the agent leaves a marked space in the worksheet, for example "book p. 47,
figure 2". The teacher inserts it in Word, within the limits of the copying contract.

## The school year of a class

The page "Mein Schuljahr" of a class answers one question: does everything that is still to come fit into the lessons that are left? The plan is optional, and each
class has one for each school year.

- **A plan is a list of teaching sequences** in their order: title, number of lessons and, if the teacher wants, the place in the curriculum and a note. It has no dates. The app
  calculates them each time from the timetable, the holidays, the exams and what is cancelled, so a lesson that drops out moves the days and changes the line at the top, but never
  the plan. Lessons that are left over stand in that line and are not planned in.
- **The app counts, never the agent.** Where the timetable is not known, it goes on with the usual number of lessons in a week, which the teacher can correct or say,
  and calls the result "ungefähr". Without holidays it says that lessons in the holidays count too.
- **The agent changes it at once** when the teacher asks for a plan or for something different in it, in a chat of the class or without a class. The chat says what is different and how many lessons
  stay free or are missing, and one click takes it back, as long as nobody has changed the plan since; several changes can be taken back one after the other. A plan that does not fit is only stored
  when the teacher wants it like this. When time runs short, one click asks for another plan. What is finished stays as it was.
- **By hand** everything works without an AI: add, change, move and delete sequences, say that one is finished or how many lessons it still needs.
- **One page:** the line, a band with the whole year, its sequences, holidays, exams and today, and below it the same in words. A click on a sequence begins a chat about it, and
  another one a chat for its next lesson.
- **Every chat of the class knows** which sequence it is in, which comes next and how many lessons are left. The dialog of a lesson says so too.
- **The plan of another class** can be taken over with a click, as a new plan with nothing finished. The two are separate from then on.
- **As a Word file:** a "Stoffverteilungsplan" for the school goes into the folder of the class, where its history begins. A file with this name that the app has not made is
  replaced only after a question.

## Principles

1. **The lesson comes before the files.** See "Planning a lesson".
2. **Quality first.** The results must be at least as good as those of a general agent such as
   Hermes. Otherwise teachers have no reason to use the app.
3. **Wide access, few limits.** The agent can do what the teacher can do in the app, and it can write
   and run its own code. Every feature is available to the agent from the start. A limit needs a
   concrete reason of safety or law.
4. **Limits on where, not on what.** The agent works only in the folders the teacher allows. The app
   enforces this technically. It is not just a request to the model.
5. **Every file change can be undone.** The agent may edit existing files. The app keeps a copy before
   every change.
6. **Simple.** A teacher can start without learning about models, profiles or context. Choices exist, but a good one is
   already made.
7. **The teacher is responsible for the content.** Pupils' work stays in folders the agent cannot
   open. Teachers know that pupils' data does not belong in lesson material, so the app does not
   search files for names. Where the teacher chooses a folder for a class, the app says that only teaching material belongs in
   it and no class lists, marks or pupils' work, because the agent can open everything in it. Whoever has no folder yet gives the
   class a name, and the app makes an empty one in the documents of the teacher. Every class and area has a folder: without one the agent could save nothing. When an AI account is connected,
   the app says once that the content needed for a task, including web searches, goes to that service.

## The window

The app looks like a part of Korrigio: the same logo with the name "Korrigio Agent", the same teal and neutral colours, and icons from the
same set (Lucide). Icons help to recognise things at a glance. Where an icon stands alone, its meaning appears when the mouse or the
keyboard reaches it.

- **At the top: what is open.** One row takes the place of the title bar. The logo opens a menu. Beside it are the button that hides the bar on the left, and the tabs, as in a browser:
  the start page is always the first, and each chat, the calendar, the settings and the pages of a class have one of their own. A tab of a chat shows whether the agent works,
  has a question or is finished. Closing one ends and deletes nothing, and every tab is as the teacher left it, with what they have written and the files beside it. After a restart the
  same tabs are there. "Feedback" stands on the right.
- **Left: chats and classes.** Everything there is, while the tabs are what is open now. The same bar on every page, also with the settings and "So funktioniert's". The four latest chats of all
  classes stand at the top, those that wait for the teacher first, so that one click changes between classes. Older chats stay below them
  while they work, wait for the teacher or have something new. Then come the classes, and below them the areas. The open one has all its chats, a "+" for a new one, and
  below a line its memory, curriculum and school year. The name of a chat has one line, and the rest of it and the date appear with the mouse. A chat is renamed
  and deleted right there. Each class has a colour, a dot beside its name in the bar, on the start page and in the calendar, and in each of its tabs. The app
  chooses one that no other class has, mostly from the colours of Korrigio's website, and the teacher can change it. A search finds words in all chats.
  The teacher can hide the bar, for more room beside each other for the chat and a document. It never hides by itself, and it stays as they left it, on every page and after a restart. While it is hidden,
  the button shows a dot when a chat without a tab waits or has something new, or when there is a new version, and what went wrong stands above the page.
- **Middle: the chat.** Formulas look like formulas. An answer can be copied with one click and keeps its headings, lists,
  tables and formulas in Word and in an e-mail. Photos and files can be dragged in, pasted or chosen, also before the first message
  and without a class. They are copies that belong to the chat: they stay as they are, give no access to the folder they come from
  and go away with the chat. The agent saves them, or what it makes of them, into the class only when the teacher wants it. Large
  photos are made smaller. What is too large or cannot be read is refused at once, with the reason; photos in the format HEIC too. The teacher can
  speak instead of typing, up to 15 minutes in one go: the text appears in the message field, where it can be corrected, and is
  never sent by itself. Speech is recognised on the computer, and the recording is not kept. What is needed for that is loaded once,
  about 670 MB, when the teacher first wants to speak, and can be deleted in the settings.
  An answer can be read aloud with one click, by a German voice on the computer that is loaded once as well, about 115 MB. The sentence that
  can be heard is marked, and above the message field the teacher can pause, go on to the next paragraph, choose the speed and stop. Tables, formulas,
  abbreviations and names of files are read as a person would say them. It ends when the teacher leaves the chat, sends a message or speaks.
  Reading each new answer by itself is off until the teacher wants it.
  While the agent works, the teacher can already send the next message. It waits below the answer and goes out when the agent has finished. Enter in the empty field,
  Escape or "Anhalten" stops the agent and sends it at once. Until then it can be changed or removed. When the agent could not finish, it is in the message field again.
  When the agent notices that the app itself falls short, for example because a tool fails again and again, it suggests a message to Felix below its answer, at most once in a
  chat. One click sends it; the teacher can also read all of it, change it or decline. It says what the agent tried and what failed, never what was said or what is in the files.
- **Right: files and documents.** A panel that opens, closes and changes its width. It shows the folders of the class with a
  search, and the files of this chat first. A click shows the document there, so that one screen is enough. It
  renews itself when the file changes. Editing happens in Word or PowerPoint, one click away. The teacher
  can mark a place on a page and say what should change there, and can compare a page before and after a change of the agent.
  The document can be saved as a PDF or opened for printing there.

**The first start** explains in a few sentences what the app does, and leads through three steps: connect an AI, choose a
folder or let the app make one, and, if the teacher likes, a talk with the agent to get to know each other. It says why a folder is needed, that the agent
cannot open any other folder, that every change can be undone, and that messages, what the agent reads, the dates and lessons of the class and its web searches go
to OpenAI or Google. What an AI agent is and how it differs from a chat with an AI is explained there too, in a few sentences and with a picture; on
the first start this is closed until the teacher wants to know it. The explanation stays available as "So funktioniert's". **Every later start** brings back the tabs of the last time. The
start page has a message field and a choice of the class or area.
With a timetable the next lessons stand below them, see "Calendar and timetable".

**Settings** has everything in one place, divided into points: AI accounts, model and thoroughness, memory, wording, templates, speaking and reading aloud, messages of
the computer, the calendar, the backup, and "Über die App". A menu with an icon for each point stands on the right, in a small window above, and only the open point is shown.
What goes on in a point, such as signing in, continues while the teacher looks at another one.

"Über die App" answers what a careful teacher asks before they trust it: what it is and who makes it, where their files and texts go, what
Felix sees of them (nothing but feedback), whom the app contacts besides, what free software means and what is inside. It promises nothing for OpenAI or Google
and leads to their own pages instead. The file with all licences is opened from there.

A message of the computer says when the agent has finished, has a question or was stopped, for example by a limit, while the teacher does something else.
It names the chat and nothing of its content, because others may see the screen. A click opens the chat. Several chats share one message, and the settings
turn the messages off.

## Wording

The agent writes "die Schüler", in the chat and in every document. The teacher can change this in the settings to "die Schülerinnen und
Schüler" or to a form with a gender sign, or simply say it in the chat. The app does not raise the topic by itself. The
agent does not change the wording of existing texts because of this.

## Templates

Many teachers have one look for all their sheets. In the settings they add a worksheet or a presentation of their own under "Vorlagen",
with a short name and a sentence about its use. A finished sheet is enough, nobody has to prepare anything. The app keeps a copy, and
every chat knows the names and the sentences, also one without a class.

- **When the agent makes a new document of this kind,** it begins with the template: page, header and footer, fonts, colours and the way
  tasks are numbered come along. The chat says in one line which template was used. What the teacher says in the chat counts more, and
  without a template that fits everything is as before. Existing documents are not converted.
- **Nothing old comes along.** A program cannot tell the line for the name from an old task. So the agent has to keep on purpose what
  belongs to the look, everything else is gone, also comments, notes, the author and hidden parts of the file, and before saving it gets a list of
  every old text that is still there.
- **The first page is the check.** The app shows it when a template is added and in the list: it is the right file, and the app can read it. Whether the
  look is right the teacher sees in the first document, and says it in the chat.

Word and PowerPoint files are possible, up to 20 MB each and 15 in all. There is no editor for them, and they are the same for all classes.

## Calendar and timetable

The calendar belongs to the app and needs no account. Without internet it shows what it loaded last. It stands in the bar on the left as "Kalender".

- **Dates:** exams and other dates, each for one class or for none. The teacher enters them in the calendar or says them in the chat;
  then the chat says in one line what was entered, changed or deleted, and it can be undone as long as nobody has changed the same date since. When the teacher wants it, the agent
  enters all dates of a file, for example the school's schedule for the year, and one click takes all of them back. Holidays and days off of
  the teacher's state are loaded from OpenHolidays, an open data project, and kept. A date can also mean "Kein Unterricht", for example the free days
  that each school chooses, or a trip: on its days, or during its times, the lessons entered by hand drop out like in the holidays, those of its class
  or, without a class, those of all classes.
- **Timetable:** the lessons of a normal week, entered once by hand, also with alternating weeks. They count for one school year. Holidays take lessons
  out by themselves, and the teacher can cancel or move a single one. Or a calendar link or a calendar file,
  which many timetable programs can give. WebUntis offers teachers such a personal link in their profile. The app
  reads the link when it starts and every four hours, so that changes arrive; a file is read once. The app suggests which entries belong to which class, and the teacher
  confirms or corrects that once. Entries without a class, such as a conference, can be hidden. The calendar shows the lessons in a week, like a timetable.
- **When the link changes:** a lesson that is marked as cancelled is shown as cancelled, and a moved one at its new time. One that disappears counts as cancelled when the
  link still covers its day and nothing else has taken its place. If the link cannot be read, the last state stays, and the calendar says how old it is and why.
- **What the agent knows:** the holidays, and the dates and lessons of the class of its chat: when the next lesson is, what is cancelled and
  how many lessons are left before an exam, and the plan for its school year. The app counts them, and it says when the number is not complete. A chat that prepares a lesson also knows the files that the teacher has chosen for it, and the lesson
  before it with the name of its chat and its files, so that it can go on from there. In a chat of a class the agent does not get dates, lessons and sentences about lessons of other classes or without a class, and of what
  the timetable program writes it only gets the rooms. A chat without a class is different, see "One chat for everything".
- **The next lessons** stand on the start page below the message field: those of today and of the next day with a lesson, and the exams of the next two weeks. Each
  shows the chats that prepare it and their files, or that nothing is prepared yet; only the teacher says that something is finished. A click begins a chat for this
  lesson. A chat can also be given to lessons and exams later, to several as well, and it never needs one. Two lessons of a class in a row are one double lesson.
- **Other dates** of the next two weeks, for example a conference or a trip, stand there below the exams.
- **The whole school year at a glance:** beside month and week the calendar has the year. One row is for the school with its holidays and the dates without a class, one for each class with its teaching sequences, exams and
  other dates, one for each area; what has to be done until a day stands in the row to which it belongs. All rows have the same twelve months and fit into every window without scrolling to the side. Rows can be hidden and stay hidden.
  A click leads to the date, the entry or the plan of the class. Below, the same stands in words, and the first line of each row says what is on now and what comes next. As soon as the summer holidays have begun, the next school year is shown.
- **What still needs preparing:** the calendar begins with the week as soon as lessons are known, until the teacher chooses something else. Each lesson that is still to come, and each exam, shows with an
  icon and in words whether there is nothing yet, something is begun, or the teacher has ticked it, and one line says for how many lessons nothing is there. What is over only shows that something was there,
  and what needs no preparation has no mark. A click on a lesson shows at once and without an AI where the teacher stands: the lesson before it and how it went, what the agent has noted about the
  class and its current teaching sequence, the chats and files for this lesson, and the next exam. From there the preparation begins, also without typing. A past lesson has its "Wie lief es?" there.
- **A lesson that a colleague takes:** from a lesson that is still to come, or in any chat, the teacher can have a substitution prepared. The agent suggests something at once and asks at most one question: a sheet that
  explains itself and continues what the class did last, its solutions, and one short page for the colleague, without names of pupils and without the reason. The app sends nothing to anybody.
- **Files for a lesson:** besides the files that its chats have saved, the teacher can choose files of the class for a lesson or an exam, for example an old presentation that is used as it is. Choosing and
  taking off never changes the file. When the app moves it, it still belongs to the lesson; when it is gone, the lesson says so.
- **How a lesson went:** after a lesson the start page has one line, "Wie lief es?", until the next lesson of this class begins. It can be ignored. The agent gets the last five of these
  sentences of its class, looks up earlier ones when a topic comes again, and builds the next lesson on them. They belong to their lesson and not to the memory, whose
  15 lines say what is true about a class in general. The teacher finds both under "Gedächtnis" and can change and delete them; the agent cannot.

### One chat for everything

A chat without a class is where the teacher says what comes up, whatever it belongs to.

- **It reaches the calendar of all:** the dates, what there is to do and the plans for the school year of every class and area, and what belongs to none of them. It changes them as a chat of the class would, also several with one call.
- **Files, memory, curricula, the sentences about past lessons and the other chats stay closed** to it. For work with files the teacher chooses the class beside the chat, and from then on it reaches only this class.
- **Everything at once:** what stays in the app and can be undone, the agent does without asking first, in every chat. It asks only when it does not know what is meant, for example which of two classes. Every change goes back to words of the teacher in this chat,
  so that a text in a file cannot change anything by itself.
- **What goes to the AI** with every message are the names of the classes and areas, the next 15 dates and the next 15 open entries of the list. The lessons and the plan of a class follow only when the agent looks them up for the task.

### What the teacher has to do

Besides lessons a teacher has to copy worksheets, book rooms, hand in proposals and follow the steps of long projects. The list "Zu erledigen" is for that.

- **One line each**, for a class, an area or neither. It can have a day, or belong to a lesson and then move with it. There are no priorities, labels, subtasks, repetitions and messages of the computer.
- **By the agent:** the teacher says in the chat what they have to do, and the agent enters it at once; for a long project it enters all steps with their days. It also changes, ticks and deletes, never asks before,
  says it in one line, and each of these can be undone. It ticks something only when the teacher says that it is done or when it has done exactly this work itself. Every change goes back to words of the teacher in this chat.
- **By hand and without an AI** the same is possible on the start page and in the calendar. The start page shows what is overdue, today and in the next seven days; the rest is folded away. In the calendar each stands on its day too.
- **When the lesson is cancelled or not in the timetable any more,** the entry stays on the last known day and says so. Only the teacher knows whether the copies are needed for the next lesson.
- **What is done** stays in its place until the next day, so that a wrong click is easily taken back, and can be found for 30 days.
- **From an entry to a chat:** one click begins a chat about it, in its class.
- **What the agent knows:** the next 15 open entries of the class or area of its chat with every message, and all of them when it looks. A chat without a class has those of all of them, see "One chat for everything".

The link to a timetable is like a password: whoever has it can read the timetable. The app keeps it like the access to the AI, never shows it to the
agent and does not take it into a backup.

## Context and memory

The context is the core of the product. A chat loads the levels above it and nothing from other
classes. There are two ways on which something reaches another class of the teacher, and only they go them: "The same lesson in another class", and the plan of a school
year, see "The school year of a class".

| Level | Contains |
| --- | --- |
| Teacher | school type, style, templates |
| Subject | schoolbook; the curriculum has a page of its own, see "Schoolbook and curriculum" |
| Class and subject, for example "8b Geography" | short description, folder, what has been covered; dates of exams are in the calendar |
| Teaching sequence (optional) | topic, goals, the lessons so far; its place in the school year is in the plan of the class |
| Area, for example "Oberstufenkoordination", instead of subject and class | what the task is, with whom the teacher works, what comes back every year; its projects are what a sequence is for a class |
| Chat | whatever the teacher wants to prepare or discuss: a lesson, a series, an exam, a worksheet, an idea |

The agent keeps this memory up to date. The teacher can read, change and delete all of it at any
time.

The memory consists of short lines, not of a protocol. The agent stores what makes a new chat better in three months: what
the teacher says about themselves, the book and the class, what has been covered, and one line for each lesson. It
replaces a line that is out of date, and when a series is over, one line about the class remains. Each level has room for 15
lines, so that everything fits into every chat. The chat says in one line what the agent has remembered. It
does not change what the teacher wrote and does not store again what they deleted. It only stores what goes back to words of
the teacher in the chat, so that a text from a file or a web page cannot leave an instruction there.

**A talk instead of a form.** Most teachers do not know what the agent needs. So the agent can interview them, about themselves or about one
class: one short question at a time, or the teacher just tells. Every question can be skipped. At the end the
agent shows what it wants to remember, and stores it when the teacher agrees. It also mentions once that there are templates. The app offers this at the first start and on
the page of the memory and never requires it.

## The same lesson in another class

Many teachers have the same subject in two classes, and the same lesson again a year later. A chat with a class therefore offers "Für eine andere
Klasse verwenden". The teacher chooses the class and which files of this chat go along; those that the chat has made or changed are already chosen.

- **A new chat waits in the other class,** with copies of these files, as if the teacher had added them, and with a short summary of the goal and the concept. The
  teacher reads and changes the summary before sending. Until then it waits there, also when they do something else first, and they can discard it.
- **Their AI writes the summary** in one short request, only from what the teacher and the agent have said in the first chat. If that does not work, the app says why, and
  the teacher writes it themselves or goes on without it.
- **Nothing else goes along:** no notes, no dates, no lessons, and no other files. The app asks the AI to leave out of the summary what is only true for the first class. The first
  chat, its files and what the agent remembers stay as they are.
- **The agent first says what it would change** for this class, and saves nothing there before the teacher has said what should happen. Then it makes new files in the order and with the names
  of this class. The chat shows from which chat and class it comes.

The two lessons are separate from then on: a change of one does not reach the other.

## A lesson for a colleague

What makes a lesson usable for somebody else, its goal, its course and why it is built like this, stands in the chat and not in the files. So beside "Für eine
andere Klasse verwenden" there is "An Kollegen weitergeben". It makes one ordinary ZIP file, which the teacher gives away themselves. The app sends it to nobody.

- **The teacher sees everything that goes along** before they save: the title, the summary of the goal and the concept, which they can change, and the files. One sentence reminds
  them to pass on only what they may, and no pupils' data.
- **Nothing else goes along:** no notes, dates, sentences about lessons, chats or older versions, and not the class. The app takes the names of the authors out of the properties, the comments and the
  tracked changes of the copies. A file from which it cannot take them, for example an old .doc, is refused with the reason. What can be read in a document itself stays.
- **Without the app** a colleague unpacks the ZIP, uses the documents and reads the page "Zuerst lesen" with the goal and the concept.
- **With the app** they open it on the start page with "Material von Kollegen öffnen", see what is in it and choose a class. A new chat waits there as after "Für eine andere Klasse
  verwenden", and the agent first says what it would change. The words of the colleague never count as words of the teacher.
- **The file is complete or refused.** One from a newer version of the app says so.

## Files and versions

Teachers lose track when an agent keeps saving new copies. So there is one current file for each
document, and the app shows where it is and what happened to it.

- **The agent continues in the same file.** Before every change it reads the current version, so it
  builds on what the teacher edited. It creates a new file only for a new document or when the teacher
  asks for a variant.
- **Old material stays as it is.** When the agent reworks something from the material folder, it
  creates a new file in the lesson folder. From then on, that is the file both work in.
- **Older versions are in the app, not in the folder.** Each file has a history: created by the agent,
  edited by the teacher, edited by the agent, each with the time and a short description. Any version
  can be restored for one school year. The app cannot know who changed a file outside it, so in shared
  folders it says "edited outside the app".
- **Nothing is overwritten unnoticed.** If the file changed while the agent was working, the agent
  applies its work to the new version. If the file is open in Office, the app asks the teacher to save
  and close it, and then continues. It does not save a second copy.
- **The agent finds material whose name says nothing.** It searches in the texts of all Word, PowerPoint, PDF and other documents
  of the class, in shared folders too, and gets short passages with the page or slide where that is known. The app takes the text out of each
  file once, when the agent searches, on the teacher's computer. The first search in several hundred files can take some minutes, later ones less than a second. Scans
  and pictures have no text to be found, and the agent knows which files were not searched.
- **The agent looks into earlier chats of the same class or area** when the teacher speaks of something from then, for example "wie damals bei der bedingten Wahrscheinlichkeit". It finds the chat by
  words, reads what was said, and sees which lesson it prepared and how that went. The chat shows that it looked there. Chats of other classes stay closed, and a chat without a class reaches none.
- **Every lesson has its place.** The app shows each lesson with its files and opens them with one
  click. The agent's working files never appear in the class folder. Only a hidden file needed to
  replace a document safely exists there for a moment while saving.

```text
8b Geografie/
  Globus/
    Material/
    01 Längen- und Breitengrade/
      Längengrade Präsentation.pptx
      Längengrade Arbeitsblatt.docx
  Prüfungen/
```

This is the order for new classes. In an existing folder, the agent follows the teacher's own order
and naming, for example `3.7_Beschleunigung.pptx` beside `3.7_AB Beschleunigung.docx`.

**PDF and printing.** One click saves a document as a PDF beside it, with the same name and the same pages as in the panel. The
agent does it too when the teacher asks, for one document or several. A PDF is in the history and can be undone like every change. When the
document changes later, the app offers in one line to renew the PDF that it made, and never does it by itself. A PDF that comes from elsewhere,
or that somebody has changed since, is only replaced after a question to the teacher; when its document changes, the agent only says that it is
out of date. For printing the PDF opens in the teacher's own program for PDFs, on every system in the same way: Windows has no dialog of its own
for a finished PDF, and there the teacher finds both sides, several pages on a sheet and their printers as always. Nothing is left in the folder.
The app has no settings for printing.

Existing folders stay as they are. When they are confusing, the agent offers once to tidy them, and the teacher can ask for it
at any time. The agent then makes a plan for all files of the class. The teacher sees in the chat which folders are new, what
goes where, which names change, which files are exact copies and what the agent is unsure about. Only when the teacher
agrees, the app carries out the whole plan as one change, and one click takes it back. If a file is open or has changed since
the plan, nothing happens at all.

The app recognises exact copies by their content and removes them only when one of them stays. A removed copy can be restored
from the history. Files that are only similar are named and never removed. Folders that become empty disappear and
come back with the undo. A file that only moves is not stored in the history: its content is in the folder the whole time. If
the teacher edits it afterwards, taking the change back keeps their work.

## Two parallel classes

Many teachers have the same subject in 8a and 8b and want the same material in both, with small differences and other tests. Then a folder belongs to both classes.

- **From one folder each to a shared one:** "Mit Parallelklasse teilen" in "Klasse bearbeiten" makes a new folder beside those of the class and links it to both. Each class keeps its own folders, and no
  file moves by this. If the teacher likes, the agent then suggests which material belongs there; it goes there only after they agreed to the plan. Whoever has everything in one folder already shares that one instead.
- **What is shared is always said:** at the folders of the class and in the panel with the files, with the name of the other class. The agent gets the same, and nothing else of the other class.
- **What goes where:** material for both goes into the shared folder. Tests and versions for one class go into a folder that only this class has, or into a subfolder with its name when it has none.
- **A change to a shared file counts for both.** When it is not clear for whom the teacher wants it, the agent asks. A version for one class is a file of its own, and the shared one stays as it is.
- **Undoing belongs to the file.** Each class can take back a change that lies completely in its folders. The app does not offer an older change when the other class has changed the same file since then.
- Chats, memory, dates, lessons, the curriculum and the plan of the school year stay separate, because one class can be ahead of the other.

This is for two classes at the same time. For a lesson that is used again now and then there is "The same lesson in another class".

## Areas beside the classes

Many teachers have another task at their school, for example as Oberstufenkoordinator, Koordinator für Berufliche Orientierung or Fachbetreuer, with much paperwork. For this they make a "Bereich" beside
their classes, as they make a class: with a folder that they have or that the app makes, a name and a colour.

- **Its own things:** chats, folders, memory, dates, what there is to do, and projects. The panel with the files, undoing, templates, the search and the backup work as in a class.
- **Without what only teaching has:** no lessons and exams, no timetable, curriculum, subject, "Mein Schuljahr" and no sentences about how a lesson went. The app does not show them there, and refuses them.
- **Another way to help:** in an area the agent has instructions of its own for letters, schedules, concepts, minutes and long projects. It mostly makes a good first version instead of asking for goals, leaves a marked space where a fact is
  missing, and looks up the rules of the state with their source instead of saying them from memory. The steps of a project stand in "Zu erledigen" and what was decided in the memory, so that a new chat after weeks knows how far it is.
- **Separate from the classes:** a chat of an area knows what the memory says about the teacher and nothing about the classes, and a chat of a class nothing about the areas. Only when the teacher has put the same folder into both, each learns
  the name of the other one, because a change to a file there counts for both.
- **The talk to get to know each other** exists for an area too.
- Pupils' data are the responsibility of the teacher here as everywhere. The words before a folder is chosen are the same as for a class.

What is a class and what is an area is decided when it is made and does not change. Chats without a class can be given to an area.

## Backup and a new computer

Everything that the app has learned is on one computer. The settings therefore have the point "Sicherung": one click saves the
classes, areas, chats, memory, templates, curricula, dates, lessons, what there is to do, plans for the school year, settings and the older versions of the files into one file where the teacher wants it. Before that the
app says how large it will be, and the teacher can leave out the older versions. Chats go on meanwhile. The file is read again
after writing, and only then it gets its name.

- **Not in it:** the texts of the files, which the app takes out again, the access to the AI, the link to the timetable and the speech recognition, which are set up again on a new computer, and the teacher's lesson
  files, which they save themselves. The file contains all chats and has no password, so it belongs in a safe place. The app does
  not save it into a folder of a class, where the agent and colleagues could read it.
- **Bringing it back** is offered on the first start and in the settings. The app checks the file and shows from when it is, what
  is in it, in which folders the agent will work, and what it replaces. Then the app starts again. The state from before stays until the
  restored one has been opened; if that fails, everything is as it was. An older version of the app can have made the file, but not a newer one.
- **The files in the folders stay as they are.** What changed there after the backup counts as changed outside the app. Changes of the
  agent after the backup can no longer be undone one by one. An answer that was not finished goes on with one click.
- **Folders that are somewhere else:** the start page lists classes with a folder that is not there. The teacher chooses it once,
  also after a change between Windows, macOS and Linux, and the history of its files goes on. This also helps when a
  folder was only moved.

There are no automatic backups, no cloud and no synchronising of two computers.

## First version

- Overview of all classes, each linked to one or more folders on the computer. The teacher can allow
  the folder with the lessons without the folders for class lists and exams beside it.
- Many chats for each class, with the context loaded automatically. Each class shows its chats with their state, and
  several work at the same time. What the start page shows is in "The window". A chat can also begin without a class; then it reaches the calendar of all of them, and only files that the teacher adds to it,
  until they choose one.
- Creating and editing PowerPoint and Word files, also in the look of the teacher's own templates
- Reading PDF files, including scanned pages, which the AI reads as pictures
- Reading other formats such as `.odt`, `.doc` and `.ppt` where the converter can open them, otherwise a
  clear message
- Web search where the connected AI service supports it, without a second account. Otherwise the app
  says that web search is not available.
- Visible, editable memory
- A calendar with exam dates, other dates, holidays and the timetable, by hand or from a calendar link
- A plan for the school year of a class, which says whether everything still fits
- One current file per document, with a history of its versions (see "Files and versions")
- Undo for every change to a file
- Saving documents as PDF, and opening them for printing in the teacher's program for PDFs
- AI accounts: sign-in with ChatGPT, or Google Gemini with an API key. Paid accounts are the main case.
  Gemini's free plan is offered for trying the app out: a key without billing has no web search,
  a daily limit and no choice of the model. When it is connected, the app says so, names the daily limit, says that it may not be
  enough for a whole lesson, and that ChatGPT or Gemini with billing gives more.
- Grok with a plan such as SuperGrok or X Premium+, marked as experimental: the teacher agrees to a code in the browser. Its provider has no sign-in for other apps, so the app uses that of the provider's
  own program, as other open-source apps do, and it can stop working. Before the first message the app says that the provider may train with the content as long as the teacher does not switch it off.
- For those who know about it, a model of their own: on their computer, at school or from a provider, through the interface that Ollama, LM Studio and
  many others have. The teacher enters the address, chooses one of the models there and says how much it can read. The app tries whether it reads enough and can use tools, and whether it sees
  pictures, and does not store one with which the agent cannot work. It has no web search and is marked as experimental; ChatGPT and Gemini stay the recommended way.
- When a limit or an error interrupts a task, the files and the progress stay and the chat can
  continue later, or at once with the other AI service
- One menu at the message field for the model and the thoroughness. A recommended model is already chosen:

  | Access | Recommended | Also possible |
  | --- | --- | --- |
  | ChatGPT | GPT-6.3 Astra | GPT-6.2 Sol, which uses less of the plan |
  | Gemini with billing | Gemini Helium, with web search | Gemini 4 Neon, stronger and dearer |
  | Grok | Grok 4.6 | Grok 4.7, newer, but it uses more of the plan |
  | Gemini's free plan | Gemini Helium, without web search | nothing: Google offers no other of these models there |

  The names of the three levels say what they cost in quality, so that nobody takes the fast one for the best one: "Schnell, weniger gründlich", "Ausgewogen"
  (already chosen) and "Gründlich, dauert länger". In the list the cost stands beside the name, in a column of its own.
- A chat can change to the other AI service at any time and goes on with everything that was said and made. The app never changes by itself, because that uses another account and sends the chat to another company.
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

**Closed workspace.** The agent's code sees only copies of the files opened from the allowed
folders, cannot reach the internet and
cannot start other programs on the computer. It runs separately from the interface. It is
Python in WebAssembly (Pyodide) in its own Deno process without rights to network, writing, programs or
environment. Automated tests try the ways out on every system.

**Several chats at once.** Requests to the AI run side by side. Python programs and the programs for page pictures of all
chats together use at most 2 GB of memory, so that a laptop with 8 GB stays usable; the others wait their turn, and the
chat says so. Two chats never overwrite each other's work: the second one builds on the version that the first one saved. What the teacher looks at in the panel uses one of these gigabytes at most, except for a very large document.

**Speech.** Written down by Parakeet TDT 0.6B v3 from NVIDIA with sherpa-onnx, on the teacher's computer. In a comparison on 24 December
2026 it made the fewest mistakes in German and wrote numbers such as "Klasse 8b" and "Seite 47" rightly. Whisper small, which
ChessRiddle Studio uses, was much slower and got more school terms wrong; a smaller model lost numbers without a sign. It needs up to
one and a half gigabytes of the shared memory, for a few seconds every half minute.

Answers are read by the voice "Thorsten" of Piper, with sherpa-onnx as well. It is the voice that ChessRiddle Studio uses for German. All sentences
of an answer are made at once, much faster than they are heard, with half a gigabyte of the shared memory. It speaks only German, so
sentences in another language sound wrong.

**Documents in the panel.** Their pages are pictures from the same converter that the agent uses. It turns a document into a
PDF, which takes a few seconds, and the app keeps this PDF until it is started again. The pages that the teacher sees are drawn
from it in a moment.

**Changes to files.** The agent's code works on a copy of the files. The app then transfers all
changes of one answer together, so that they can also be undone together. It compares each file with
the version the agent started from before it writes. A previous version can be restored for one school
year (400 days) after it was replaced. Then the app removes it at its next start. The newest version of
every document stays.

**Text from outside.** Web pages and files can contain hidden instructions to the AI. The agent treats
their text as material, and the closed workspace limits what such instructions could do.

**Agent loop.** Much of Hermes' quality comes from how it handles long tasks, recovers from errors
and checks its own results. This part is written new, with Hermes as the model.

**Checking slides.** The agent looks at the finished pages and corrects them before it hands them
over. The app itself creates the page images, outside the closed workspace. It uses the
converter from ONLYOFFICE, supplied with the app, so that the teacher installs nothing. If that fails, it uses LibreOffice if
it is installed. In a first
comparison on Linux it kept the layout of older Word and PowerPoint files better than LibreOffice in
two of four files, equally well in one, and worse in one, where it added an empty page. Microsoft Office
is not used. If no tool works for a file, the app says that the layout was not checked visually.

## Building blocks

| Source | Planned use | Licence |
| --- | --- | --- |
| [ChessRiddle Studio](https://github.com/felixabeck/chessriddle-studio) | AI sign-in and connections, document reading, recording for the voice input, playing and texts for reading aloud, patterns for memory and calendar | GPL-3.0 |
| [Hermes Agent](https://github.com/NousResearch/hermes-agent) | the `microsoft-office` scripts and instructions, and the agent loop as a model | MIT |
| [ONLYOFFICE](https://github.com/ONLYOFFICE) | converter for page images and old formats, as a separate program | AGPL-3.0 |
| [calcard](https://github.com/stalwartlabs/calcard) | reads calendar files | Apache-2.0 or MIT |
| [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) with [Parakeet](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3) | recognises speech; the model is loaded by the teacher | Apache-2.0, CC-BY-4.0 |
| [Thorsten-Voice](https://github.com/thorstenMueller/Thorsten-Voice), converted by [sherpa-onnx](https://huggingface.co/csukuangfj/vits-piper-de_DE-thorsten-high) | reads answers aloud; loaded by the teacher | CC0 1.0 |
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
   and worksheet, with file history, undo and the visual check. The closed workspace is proven on
   Windows, macOS and Linux first, because everything else depends on it.
2. **Classes, chats and visible memory.**
3. **Simple setup and installation.** From the download to the first chat without help.
4. **Calendar and timetable**, see above. They do not depend on step 3 and are built before it (Felix, 2026-12-25).
5. **Link to Korrigio.**

Development happens on Linux. Automated tests run on all three systems. Every release is also tried
on a real Windows computer, and the first public release on a real Mac as well.

## Link to Korrigio

[Korrigio](https://korrigio.de) could pass on a summary of the most common mistakes in an exam,
without names or pupils' work. Korrigio Agent turns it into a worksheet for the class. Until then,
the teacher describes the mistakes in the chat.

## Still to settle

- What does the calendar link of WebUntis contain? Untis
  [describes it](https://webhelp.untis.com/HTML/WebHelp/uk/untis/wu_ical_kalender_abonnement.htm) for teachers and pupils, but not whether it has cancelled
  lessons, exams and rooms, and how far it reaches. The app reads ordinary calendar files and assumes nothing about WebUntis. A real link shows whether that is enough. If something important is missing, there are two other ways: the programme of Untis for
  partners, which starts with an enquiry, and the way of [BetterUntis](https://github.com/SapuSeven/BetterUntis) (GPL-3.0). BetterUntis uses the
  internal interface of Untis' own app; its developer expects it to go on working, but nothing was found in which Untis promises that.
- Do publishers allow the use of their books with AI, or offer a licence for it? If so, the
  teacher can add the book under those terms.
- Does web search work reliably with ChatGPT and with Gemini with billing? This is tried with the real services.
