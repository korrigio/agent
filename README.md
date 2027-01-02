# Korrigio Agent

**Dein KI-Agent für die Unterrichtsvorbereitung**

Korrigio Agent is a free, open-source desktop app that helps teachers prepare their classes.
The teacher discusses a lesson, a whole chapter or an exam with the agent and gets the files it needs, such as a
worksheet, a game or a presentation. Material of their own can help, but none is needed.

**[Download the newest version](https://github.com/korrigio/agent/releases/latest)** for Windows (`-setup.exe`), Macs with a chip of
Apple (`.dmg`) and Debian or Ubuntu (`.deb`). The app says when there is a newer one. [What is new](CHANGELOG.md) is written in German.

## The idea

- **Works with your files.** The agent reads and edits material in the folders you allow. No uploading
  and downloading in a browser. Every change can be undone. The content needed for a task is sent to
  the AI service you connect.
- **Knows your class.** Every chat starts with the right context: you, the subject and this class. You
  can see and change everything the agent remembers.
- **Simple.** No switching between profiles and no long settings pages.
- **One current file.** You and the agent work in the same file. Older versions are kept in the app.
- **Your own AI account.** Sign in with ChatGPT, or connect Google Gemini with an API key. A Grok plan such as SuperGrok works as well,
  and so does a model that you run yourself, for example with Ollama or LM Studio (both experimental).
- **Pupils' work stays out.** The agent cannot open folders you have not allowed.

The full product concept is in [docs/CONCEPT.md](docs/CONCEPT.md).

## Relationship to Korrigio

[Korrigio](https://korrigio.de) is a separate web app that assists teachers with correcting exams.
There, the teacher checks and decides everything. Korrigio Agent prepares classes and does not
correct or grade pupils' work.

## Contributing

Please never add pupils' data, schoolbook pages or other people's teaching material to this
repository, its issues or its tests.

## Licence

[GNU General Public License v3.0](LICENSE). The licence covers everything in this repository: code,
instructions, templates and documentation. Parts taken from other projects keep their own notices.
The licence grants no rights to the name "Korrigio", which is a registered German trademark, nor to its logo, the
fountain pen. The picture of Felix Beck in `src/felix.jpg` is not covered either; it may only be used in this app.
