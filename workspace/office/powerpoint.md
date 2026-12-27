# Presentations (.pptx)

`python-pptx` is there, and scripts for the usual steps. The result of a script is printed as JSON.
Slides count from 0 in the scripts and from 1 in the pictures of the pages.

```python
import json, office
json.dump({
    "slide_size": "16:9",
    "slides": [
        {"layout": "title", "title": "Längen- und Breitengrade", "subtitle": "Geografie 8b"},
        {"layout": "title_content", "title": "Wo liegt Kairo?", "bullets": ["30° Nord", "31° Ost"], "notes": "Atlas S. 12"},
    ],
}, open("deck.json", "w"))
office.run("pptx_create", "deck.json", "Präsentation.pptx")
office.run("pptx_edit", "Präsentation.pptx", "--replace-text", "Kairo", "Berlin")
office.run("pptx_read", "Präsentation.pptx", "--outline")
```

| Step                                                                         | Call                                                                                                                          |
| ---------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| Create from a JSON file, all fields: `import pptx_create; help(pptx_create)` | `pptx_create SPEC OUT`                                                                                                        |
| Outline, notes, pictures                                                     | `pptx_read FILE --outline`, `--notes`, `--images FOLDER`                                                                      |
| Replace text and keep its format                                             | `pptx_edit FILE --replace-text OLD NEW`                                                                                       |
| Copy, remove, move a slide                                                   | `pptx_edit FILE --duplicate-slide N`, `--remove-slide N`, `--move-slide FROM TO`                                              |
| Exchange a picture and keep place and size                                   | `pptx_edit FILE --swap-image N NAME NEW.png`                                                                                  |
| Notes, footer, slide number, background, link                                | `--set-notes N TEXT`, `--set-footer N TEXT`, `--enable-slide-number N`, `--set-background N RRGGBB`, `--hyperlink N TEXT URL` |
| Change the data of a chart                                                   | `pptx_edit FILE --chart-data SPEC.json`                                                                                       |
| Fill `{{name}}` in a template, add slides in its look                        | `pptx_from_template TEMPLATE OUT --values VALUES.json`                                                                        |

A slide show (`.ppsx`) opens with `office.open_presentation(path)`; save it as `.pptx`. For
everything else write `python-pptx` code. These files are packages: never change their XML as text.

## Formulas

Formulas are real formulas, never pictures or `x^2`:

```python
from formula import add_formula, frac, sup
from pptx import Presentation
from pptx.util import Inches
deck = Presentation()
slide = deck.slides.add_slide(deck.slide_layouts[5])
slide.shapes.title.text = "Beschleunigte Bewegung"
box = slide.shapes.add_textbox(Inches(1), Inches(2), Inches(8), Inches(1))
add_formula(box.text_frame.paragraphs[0], "s = ", frac("1", "2"), "a", sup("t", "2"))
deck.save("Formel.pptx")
```

## In the look of another presentation

When a template of the teacher fits, or when they want new slides to look like old ones, begin with
that file and not with an empty presentation. Look at its pages first. It is mostly a finished
presentation: its look comes along, its content never.

```python
import template
look = template.load("Präsentation.pptx")
look.show()                              # the layouts, and the shapes of each slide with their numbers
deck = look.start(keep=[0, 1, 1])        # the title slide and slide 1 twice, everything else is gone
first, second, third = deck.slides
template.write(first.shapes.title, "Das Klima der Erde")
template.write(first.shapes[1], "Geografie 8b")
for slide, title, lines in [(second, "Die Tropen", ["warm", "feucht"]), (third, "Die Polargebiete", ["kalt"])]:
    template.write(slide.shapes.title, title)
    template.write(slide.shapes[1], *lines)      # each line is a paragraph that looks like the old one in its place
look.save(deck, "Klima.pptx")            # names the old texts that are still in it
```

- Keep a slide for each kind that you need and replace all its texts. Remove pictures and shapes of
  the old topic: `shape._element.getparent().remove(shape._element)`. A new slide from a layout is
  `deck.slides.add_slide(deck.slide_layouts[N])`.
- A slide with a chart can be kept only once, and its old numbers come with it.
- `save` prints what is the same as in the template. The school or a logo belongs to the look.
  Replace everything else, then look at the pages of both side by side.
- For the rest, what the template shows counts more than the advice below.

## Slides for class

- One idea on a slide and little text: the class reads it from the last row. Text at least 20 pt,
  titles larger.
- Strong contrast, few colours, the same place for the same thing on every slide.
- What the teacher says belongs into the notes, not on the slide.
- Draw diagrams with shapes or with matplotlib at 200 dpi or more, with large labels.
- In an existing presentation use its own layouts, fonts, colours and numbering for new slides.
- An empty or almost empty slide can be a pause on purpose. Ask before you fill or remove one.

## Traps

- German is the language in which PowerPoint checks a text, without your doing. When a text is in
  another language, say it after writing it:
  `import language; language.mark(slide.shapes[1], "en-GB")`, also with a paragraph, a cell, a slide
  or the whole presentation.
- PowerPoint does not make a text box larger or the text smaller by itself here. Long titles and
  lists run over the edge or into other things: look at every page.
- A slide with a chart cannot be copied. Make a new slide with a new chart.
- The empty presentation of `python-pptx` is 4:3, the script makes 16:9.
- Empty placeholders stay visible while editing. Remove the ones you do not use.
