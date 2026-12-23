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

## Worksheets for class

- A4, at least 11 pt, a clear font, margins of about 2 cm. One look for all headings and tasks.
- Number the tasks. Leave room for the answers that fits the task: lines, a grid, or a table to fill
  in.
- Tasks match the rest of the lesson: the same terms, symbols and diagrams.
- A solution is a file of its own and only made when the teacher wants one.
- A diagram has labels that can be read in black and white. Draw it with matplotlib at 200 dpi or
  more.

## Traps

- Word splits text into pieces with the same look. Run `normalize` before replacing longer texts.
- `set-cell` and `cell.text = …` remove the format in the cell.
- A style must exist in the file. In German files the styles have German names in Word, but
  `python-docx` finds the built-in ones under the English name, for example `Heading 1`.
- Two numbered lists can continue counting instead of starting again at 1. Look at the page.
- Word fills in page numbers and the table of contents when the file is opened.
