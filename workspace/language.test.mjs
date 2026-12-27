import { check, expect, succeed } from "./testing.mjs";

/** Prints each text of a file with the language that it has itself, and the one of all others. */
const SHOW = `
import re, zipfile
from lxml import etree
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
A = "{http://schemas.openxmlformats.org/drawingml/2006/main}"
def show(path):
    with zipfile.ZipFile(path) as package:
        parts = {name: etree.fromstring(package.read(name)) for name in package.namelist() if name.endswith(".xml")}
    print("==", path)
    for name, root in sorted(parts.items()):
        for run in root.iter(W + "r", A + "r"):
            text = "".join(run.itertext(W + "t", A + "t"))
            word = run.find(f"{W}rPr/{W}lang")
            slide = run.find(A + "rPr")
            own = word.get(W + "val") if word is not None else slide.get("lang") if slide is not None else None
            text += " (chart)" if "/charts/" in name else ""
            if text and "Layout" not in name and "Master" not in name:
                print(f"{text}: {own}")
    everything = {name: etree.tostring(root).decode() for name, root in parts.items()}
    base = " ".join(everything.get(name, "") for name in ("word/styles.xml", "word/settings.xml", "ppt/presentation.xml"))
    print("default", sorted(set(re.findall(r'<w:(?:lang|themeFontLang)[^>]*w:val="([^"]*)"|lang="([^"]*)"', base))))
    # Only Word 2010 reads the effects.
    print("American in", sorted(name for name, text in everything.items() if name != "word/stylesWithEffects.xml" and re.search(r'w:val="en-US"|lang="en-US"', text)))
`;

/** Runs code, and then shows what is in the files that came out of the workspace. */
async function shown(code, options) {
  const { files, output } = await succeed(code, options);
  const names = Object.keys(files).filter((name) => /\.(docx|pptx)$/.test(name)).sort();
  // Under another ending, so that the app does not touch them a second time.
  const { output: languages } = await succeed(
    `${SHOW}\nfor name in ${JSON.stringify(names)}:\n    show(name + ".zip")`,
    { files: Object.fromEntries(names.map((name) => [`${name}.zip`, files[name]])) },
  );
  return { files, output, languages };
}

Deno.test("a new Word file is German, and a text in another language has its own", async () => {
  const { files, languages } = await shown(`
import json, office, language
from docx import Document
sheet = Document()
sheet.add_paragraph("Übersetze den Text.")
english = sheet.add_paragraph()
english.add_run("The dog is ").bold = True
english.add_run("here.")
language.mark(english, "en-GB")
table = sheet.add_table(1, 2)
table.cell(0, 0).text, table.cell(0, 1).text = "Hund", "le chien"
language.mark(table.cell(0, 1), "fr-FR")
sheet.sections[0].header.paragraphs[0].text = "Klasse 8b"
sheet.save("a.docx")
json.dump({"footer": "Seite", "blocks": [{"type": "paragraph", "text": "Miss."}]}, open("spec.json", "w"))
office.run("docx_create", "spec.json", "b.docx")
whole = Document()
whole.sections[0].footer.paragraphs[0].text = "Page"
whole.add_paragraph("Read the text.")
language.mark(whole, "en-US")
import os; os.makedirs("Ordner"); whole.save("Ordner/c.docx")
office.run("docx_validate", "a.docx")
`);
  expect(
    languages,
    "== Ordner/c.docx.zip\nRead the text.: en-US\nPage: en-US\ndefault [('de-DE', '')]\n",
    "== a.docx.zip\nÜbersetze den Text.: None\nThe dog is : en-GB\nhere.: en-GB\nHund: None\nle chien: fr-FR\nKlasse 8b: None\n" +
      "default [('de-DE', '')]\nAmerican in []\n",
    "== b.docx.zip\nMiss.: None\nSeite: None\ndefault [('de-DE', '')]\nAmerican in []\n",
  );
  // A second time nothing changes, and a file from before gets its language with the next change.
  const again = await shown(
    `
import zipfile
from docx import Document
sheet = Document("a.docx"); sheet.add_paragraph("Neu"); sheet.save("a.docx")
with zipfile.ZipFile("b.docx") as given:
    parts = {name: given.read(name) for name in given.namelist()}
with zipfile.ZipFile("b.docx", "w") as old:
    for name, content in parts.items():
        old.writestr(name, content.replace(b"de-DE", b"en-US"))
Document().save("old.zip")
`,
    { files: { "a.docx": files["a.docx"], "b.docx": files["b.docx"] } },
  );
  expect(again.languages, "The dog is : en-GB\n", "Neu: None\n");
  check(again.languages.split("American in []").length === 3, again.languages);
  // One that the code did not change stays as it is.
  const old = again.files["old.zip"];
  const { files: left } = await succeed("print()", { files: { "old.docx": old } });
  check(left["old.docx"].join() === old.join(), "a file was changed without a reason");
});

Deno.test("a new presentation is German everywhere", async () => {
  const { languages } = await shown(`
import json, office, language
from pptx import Presentation
from pptx.chart.data import CategoryChartData
from pptx.enum.chart import XL_CHART_TYPE
from pptx.util import Inches
json.dump({"slides": [{"title": "Der Globus", "bullets": ["Norden"], "footer": "Geografie", "slide_number": True, "notes": "Atlas",
    "tables": [{"rows": [["Stadt"]]}], "shapes": [{"text": "Merke"}],
    "charts": [{"title": "Werte", "categories": ["a"], "series": {"b": [1]}}]}]}, open("deck.json", "w"))
office.run("pptx_create", "deck.json", "a.pptx")
deck = Presentation("a.pptx")
box = deck.slides[0].shapes.add_textbox(0, 0, Inches(1), Inches(1))
box.text_frame.text = "Good morning"
language.mark(box, "en-GB")
language.mark(deck.slides[0].shapes.title.text_frame.paragraphs[0].runs[0], "fr-FR")
deck.save("a.pptx")
deck = Presentation()
deck.slides.add_slide(deck.slide_layouts[5]).shapes.title.text = "Good evening"
deck.slides[0].notes_slide.notes_text_frame.text = "Say hello"
data = CategoryChartData(); data.categories = ["a"]; data.add_series("b", (1,))
chart = deck.slides[0].shapes.add_chart(XL_CHART_TYPE.PIE, 0, 0, Inches(3), Inches(3), data)
chart.chart.chart_title.text_frame.text = "Rain"
language.mark(deck, "en-US")
deck.save("b.pptx")
chart.chart.chart_title.text_frame.text = "Sun"
language.mark(chart, "en-GB")
deck.save("c.pptx")
`);
  const [first, second] = languages.split("== b.pptx.zip\n");
  expect(first, "Der Globus: fr-FR\n", "Good morning: en-GB\n", "American in []\n");
  for (const text of ["Norden", "Geografie", "Atlas", "Stadt", "Merke", "Werte (chart)"]) {
    expect(first, `${text}: de-DE\n`);
  }
  expect(first, "default [('', 'de-DE')]\n");
  expect(second, "Rain (chart): en-US\nSay hello: en-US\nGood evening: en-US\n");
  expect(second, "== c.pptx.zip\nSun (chart): en-GB\n");
});

/** Documents of a teacher: nothing in them says that they began as an empty one of the two packages. */
const TEACHER = `
from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from pptx import Presentation
def word(path, default, *texts, style=None):
    sheet = Document()
    sheet.core_properties.comments, sheet.core_properties.author = "", "x"
    sheet.styles.element.find(".//" + qn("w:lang")).set(qn("w:val"), default)
    if style:
        element = OxmlElement("w:lang"); element.set(qn("w:val"), style)
        sheet.styles["Normal"].element.get_or_add_rPr().append(element)
    for text, own in texts:
        run = sheet.add_paragraph().add_run(text)
        if own:
            element = OxmlElement("w:lang"); element.set(qn("w:val"), own)
            run._r.get_or_add_rPr().append(element)
    sheet.save(path)
def slides(path, own, text):
    deck = Presentation()
    deck.core_properties.comments = ""
    deck.slides.add_slide(deck.slide_layouts[5]).shapes.title.text = text
    if own:
        deck.slides[0].shapes.title.text_frame.paragraphs[0].runs[0]._r.get_or_add_rPr().set("lang", own)
    deck.save(path)
`;

Deno.test("a template keeps its language, except the English of its program", async () => {
  const { languages } = await shown(`${TEACHER}
import json, office, os, template
from pptx.chart.data import CategoryChartData
from pptx.enum.chart import XL_CHART_TYPE
german, english = "Beschreibe die Karte und nenne das Land.", "Describe the map and write to your friend."
word("german.docx", "en-US", (german, None))
word("english.docx", "en-GB", (english, None))
word("french.docx", "en-US", ("Écoute le texte et réponds avec une phrase.", None))
word("austrian.docx", "de-AT", (german, None))
word("tagged.docx", "en-US", (german, "de-DE"), ("Klasse", "en-US"))
word("wrong.docx", "de-DE", (german, "en-US"))
word("both.docx", "de-DE", (german, None), (english, "en-GB"), ("dog, cat", "en-GB"))
word("words.docx", "de-DE", (german, None), ("dog, cat", "en-GB"))
word("style.docx", "de-DE", (german, None), style="en-US")
word("empty.docx", "en-US")
for path in sorted(os.listdir()):
    look = template.load(path)
    sheet = look.start(keep=range(len(look.parts)))
    look.save(sheet, path)
word("filled.docx", "en-US", (german + " {{name}}", None))
json.dump({"name": "Rom"}, open("values.json", "w"))
office.run("docx_template", "filled.docx", "values.json", "filled.docx")
slides("filled.pptx", "en-US", german)
json.dump({"slides": [{"layout": 5, "title": "Neu"}]}, open("slides.json", "w"))
office.run("pptx_from_template", "filled.pptx", "filled.pptx", "--add-slides", "slides.json")
slides("french.pptx", "fr-FR", "Nommez les pays.")
deck = Presentation("french.pptx")
for format in deck.element.iter("{*}defRPr"):
    format.attrib.pop("lang", None)
deck.save("french.pptx")
slides("german.pptx", "en-US", german)
slides("english.pptx", "en-US", english)
for path in ("german.pptx", "english.pptx", "french.pptx"):
    look = template.load(path)
    deck = look.start(keep=[0])
    slide = deck.slides.add_slide(deck.slide_layouts[5])
    slide.shapes.title.text = "Neu"
    data = CategoryChartData(); data.categories = ["a"]; data.add_series("b", (1,))
    slide.shapes.add_chart(XL_CHART_TYPE.PIE, 0, 0, 999, 999, data).chart.chart_title.text_frame.text = "Werte"
    look.save(deck, path)
`);
  const german = "Beschreibe die Karte und nenne das Land.";
  const english = "Describe the map and write to your friend.";
  for (
    const [name, texts, language] of [
      ["german.docx", `${german}: None`, "de-DE"],
      ["english.docx", `${english}: None`, "en-GB"],
      ["french.docx", "Écoute le texte et réponds avec une phrase.: None", "fr-FR"],
      ["austrian.docx", `${german}: None`, "de-AT"],
      ["tagged.docx", `${german}: de-DE\nKlasse: de-DE`, "de-DE"],
      ["wrong.docx", `${german}: de-DE`, "de-DE"],
      ["both.docx", `${german}: None\n${english}: en-GB\ndog, cat: en-GB`, "de-DE"],
      ["words.docx", `${german}: None\ndog, cat: en-GB`, "de-DE"],
      ["style.docx", `${german}: None`, "de-DE"],
    ]
  ) {
    const part = languages.split(`== ${name}.zip\n`)[1].split("\n==")[0];
    check(
      part.startsWith(`${texts}\n`) && part.includes(`('${language}', '')`),
      `${name}: ${part}`,
    );
    if (language !== "en-GB") check(part.includes("American in []"), `${name}: ${part}`);
  }
  expect(
    languages,
    "== empty.docx.zip\ndefault [('de-DE', '')]\n",
    `== filled.docx.zip\n${german} Rom: None\ndefault [('de-DE', '')]\nAmerican in []\n`,
    `== filled.pptx.zip\n${german}: de-DE\nNeu: de-DE\ndefault [('', 'de-DE')]\nAmerican in []\n`,
    `== french.pptx.zip\nWerte (chart): fr-FR\nNommez les pays.: fr-FR\nNeu: fr-FR\n`,
    `== german.pptx.zip\nWerte (chart): de-DE\n${german}: de-DE\nNeu: de-DE\ndefault [('', 'de-DE')]\nAmerican in []\n`,
    `== english.pptx.zip\nWerte (chart): en-US\n${english}: en-US\nNeu: en-US\n`,
  );
});

Deno.test("a document of the teacher keeps its languages when the agent changes it", async () => {
  const { files } = await succeed(`${TEACHER}
word("a.docx", "en-US", ("Der Hund ist nicht da.", None))
slides("a.pptx", None, "Der Hund ist nicht da.")
`);
  const { languages, files: after } = await shown(
    `
from docx import Document
from pptx import Presentation
sheet = Document("a.docx"); sheet.add_paragraph("Neu"); sheet.save("a.docx")
deck = Presentation("a.pptx"); deck.slides[0].shapes.title.text = "Neu"; deck.save("a.pptx")
`,
    { files },
  );
  check(!languages.includes("de-DE"), languages);
  check("a.docx" in after, Object.keys(after).join());
});

Deno.test("says what is no language, and which file could not be read", async () => {
  const { files, output } = await succeed(`
import language
from docx import Document
for target, name in [(Document(), "Englisch"), ("text", "en-GB")]:
    try:
        language.mark(target, name)
    except ValueError as error:
        print(error)
open("half.docx", "w").write("x")
`);
  expect(output, '"Englisch" is no language like "en-GB"\n', "only a text, a cell");
  expect(output, "The language of /work/half.docx could not be set: ");
  check(files["half.docx"].length === 1, "the file is gone");
});
