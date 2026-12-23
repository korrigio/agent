# Korrigio Agent

**Dein KI-Agent für die Unterrichtsvorbereitung**

Korrigio Agent is a planned free, open-source desktop app that helps teachers prepare their classes.
The teacher chooses a class, describes a task and gets finished files back, such as a PowerPoint
presentation with a matching worksheet, built from their own material.

> **Status:** concept. There is no app to download yet.

## The idea

- **Works with your files.** The agent reads material in the folders you allow and saves its results
  there as new files. No uploading and downloading in a browser. The content needed for a task is
  sent to the AI service you connect.
- **Knows your class.** Every session starts with the right context: you, the subject and this class.
- **Simple.** No switching between profiles and no long settings pages.
- **Your own AI account.** You connect a supported AI service. Which ones are offered is still open.
- **A separate area for pupils' work.** The agent cannot open it. How the app handles pupils' data
  that ends up in an allowed folder is still open.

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
The licence grants no rights to the name "Korrigio", which is a registered German trademark.
