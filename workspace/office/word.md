# Word files (.docx)

`python-docx` is there, and scripts for the usual steps. The result of a script is printed as JSON.

```python
import json, office
json.dump({
    "page": {"width_mm": 210, "height_mm": 297, "margins_mm": {"top": 20, "bottom": 20, "left": 20, "right": 20}},
    "blocks": [
        {"type": "heading", "text": "Längen- und Breitengrade", "level": 1},
        {"type": "paragraph", "text": "Name: ____________________    Datum: ____________"},
        {"type": "numbered_list", "items": ["Bestimme die Lage von Berlin.", "Erkläre den Unterschied."]},
        {"type": "table", "header": ["Stadt", "Breite", "Länge"], "rows": [["Berlin", "", ""]], "style": "Table Grid"},
    ],
}, open("spec.json", "w"))
office.run("docx_create", "spec.json", "Arbeitsblatt.docx")
office.run("docx_edit", "replace", "Arbeitsblatt.docx", "--find", "Berlin", "--replace", "Kairo")
```

| Step                                                                         | Call                                                                                     |
| ---------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| Create from a JSON file, all fields: `import docx_create; help(docx_create)` | `docx_create SPEC OUT`                                                                   |
| Outline, text, styles, tracked changes, pictures                             | `docx_read FILE --structure`, `--text`, `--styles`, `--revisions`, `--images FOLDER`     |
| Replace text and keep its format                                             | `docx_edit replace FILE --find A --replace B`                                            |
| Set a table cell, insert, delete or style a paragraph                        | `docx_edit set-cell`, `insert`, `delete`, `style` (each with `--help`)                   |
| Merge pieces of text with the same format                                    | `docx_edit normalize FILE`                                                               |
| "Seite X von Y", table of contents                                           | `docx_edit page-numbers FILE`, `docx_edit toc FILE --index N`                            |
| Fill `{{name}}` in a template                                                | `docx_template TEMPLATE VALUES.json OUT --strict`                                        |
| Tracked changes and comments                                                 | `docx_revisions list`, `accept-all`, `reject-all`; `docx_comments list`, `add`, `delete` |
| Check the file                                                               | `docx_validate FILE`                                                                     |

For everything else write `python-docx` code. These files are packages: never change their XML as
text.

## Formulas

Formulas are real formulas, never pictures or `x^2`:

```python
from docx import Document
from formula import add_formula, frac, root, sub, sup
sheet = Document()
line = sheet.add_paragraph("Für das Feld gilt: ")
add_formula(line, "E = ", frac("U", "d"))
add_formula(sheet.add_paragraph(), sub("v", "0"), " = ", root(["2", sub("a", "x"), "s"]), " + ", sup("t", "2"))
sheet.save("Formeln.docx")
```

## In the look of another document

When a template of the teacher fits, or when they want a new sheet to look like an old one, begin
with that file and not with an empty document. Look at its pages first. It is mostly a finished
sheet: what belongs to its look comes along, its content never.

```python
import template
look = template.load("Arbeitsblatt.docx")
look.show()                                       # the header, the footer and the parts with their numbers
sheet = look.start(keep=[1])                      # page, header, footer and fonts, and only the line for the name
title = look.add(sheet, 0, "Das Klima der Erde")  # looks like part 0, here the title
look.add(sheet, 2, "Beschreibe die Karte.")       # looks like part 2, a task, and is numbered like it
table = look.add(sheet, 4)                        # the same table, empty
template.write(table.cell(0, 0), "Klimazone")
look.save(sheet, "Klima Arbeitsblatt.docx")       # names the old texts that are still in it
```

- Keep only what is on every sheet of this kind: the line for name, class and date, the logo, the
  frame around the title. Never keep tasks, solutions or pictures of the old topic.
- A kept part comes with its old words. Change them with `template.replace(sheet, old, new)`, which
  also reaches the header and text boxes, for example an old topic, class or date there.
- Give a text in several pieces when `show` puts a plus between them:
  `look.add(sheet, 3, "Aufgabe 1:", " Miss …")`. Each piece gets the format of the piece in its
  place.
- Number, name and mark the tasks as the template does, with points in the same way. The part that
  you copy can also be an empty line. Rows of underscores or dots to write on can be copied too,
  because the solution fills them. Make all other lines for answers with `add_lines`, see below.
- Formulas and pictures go into a new part: `add_formula(look.add(sheet, 3, ""), …)`.
- `save` prints what is the same as in the template. "Name:" and the school belong to the look.
  Replace everything else, then look at the pages of both side by side.
- For the rest, what the template shows counts more than the advice below.

## Room for answers, and the solution

The solution is the finished sheet, filled in. It is made from the file of the sheet and never
written again, so everything stands in the same place in both.

```python
import solution
from docx import Document
from docx.shared import Mm
from formula import frac
sheet = Document()
sheet.add_paragraph("1. Berechne die Feldstärke.")
solution.add_lines(sheet, 2, height_mm=11)        # 9 mm without a number; a fraction needs 11
sheet.add_paragraph("2. Kairo liegt bei ______________ Breite.")
sheet.add_paragraph("3. Kairo liegt in Asien.  ☐ wahr  ☐ falsch")
table = sheet.add_table(2, 2, style="Table Grid")
table.cell(0, 0).text, table.cell(0, 1).text, table.cell(1, 0).text = "Stadt", "Land", "Oslo"
table.rows[1].height = Mm(9)
sheet.save("Feld Arbeitsblatt.docx")

filled = solution.load("Feld Arbeitsblatt.docx")  # title="Erwartungshorizont" for another word at the top
filled.lines("1. Berechne die Feldstärke.", ("E = ", frac("U", "d")), " mit U = 20 V")  # a formula is a tuple
filled.gaps("2. Kairo liegt bei ____ Breite.", "30° Nord")  # one answer for each gap
filled.tick("3. Kairo liegt in Asien. ☐ wahr ☐ falsch", "falsch")
filled.write(filled.table("Oslo").cell(1, 1), "Norwegen")
filled.save("Feld Lösung.docx")                   # names what is still empty
```

- Make lines only with `add_lines`, and gaps within a text with underscores. A task is named by its
  whole text as `read_text` prints it, with its numbers and formulas; how long a gap is does not
  matter. In a table that is the text of one cell without the "|".
- For `lines` give everything from the task to its lines, also over several paragraphs with "\n" and
  with "[picture]" where a picture is. With another text or a picture between them the answer is
  refused, because the lines could belong to another task. Look at such a picture before you name
  it: it can be a task of its own.
- An empty answer is refused. What stays empty is left out, and `save` names it.
- An answer that does not fit is refused. Then shorten it, or make more room on the sheet and begin
  the solution again.
- Draw into the same picture: keep the program for it, run it again with the addition in `C00000`
  and the same `figsize`, without `bbox_inches="tight"`, and put it in with
  `filled.picture("feld.png", "feld Lösung.png")`. For a picture that you did not make, draw on a
  copy with `pillow`.
- `filled.document` is the document of `python-docx`, for everything else. Hints for the teacher
  begin on a new page at the end: `add_heading(…).paragraph_format.page_break_before = True`.
- Keep the program for the solution as a file in your working folder. When the sheet has changed,
  also by the teacher, first read the sheet as it is now, solve every changed task again and correct
  its answer in the program together with the text of the task. The program is refused where the
  text of a task has changed, but not where only a picture, another cell of a table or a text that
  you did not name is different. Never put in a new text without solving the task again. Then run
  it. If the teacher has changed the solution itself, change only the place in it that is meant.
- On a sheet of the teacher, rows of underscores or dots are filled as well. Where they have other
  lines, write as well as it goes, look whether something has moved, and say what you could not fill
  in.

## Worksheets for class

- A4, at least 11 pt, a clear font, margins of about 2 cm. One look for all headings and tasks.
- Number the tasks. Leave room for the answers that fits the task: lines, a grid, or a table to fill
  in, whose rows have a fixed height. By hand an answer needs about twice the room of a printed one.
- Tasks match the rest of the lesson: the same terms, symbols and diagrams.
- A diagram has labels that can be read in black and white. Draw it with matplotlib at 200 dpi or
  more.

## Traps

- German is the language in which Word checks a document, without your doing. When a text is in
  another language, say it after writing it:
  `import language; language.mark(sheet.paragraphs[3], "en-GB")`, also with a run, a cell, a table
  or the whole document.
- Word splits text into pieces with the same look. Run `normalize` before replacing longer texts.
- `set-cell` and `cell.text = …` remove the format in the cell.
- A style must exist in the file. In German files the styles have German names in Word, but
  `python-docx` finds the built-in ones under the English name, for example `Heading 1`.
- Two numbered lists can continue counting instead of starting again at 1. Look at the page.
- Word fills in page numbers and the table of contents when the file is opened.
