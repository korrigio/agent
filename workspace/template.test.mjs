import { check, succeed } from "./testing.mjs";

/** A finished worksheet with everything that can stand in the way, and a finished presentation. Every old text has "alt". */
const TEMPLATES = `
import re, zipfile
from docx import Document
from docx.enum.section import WD_SECTION
from docx.opc.constants import RELATIONSHIP_TYPE
from docx.opc.packuri import PackURI
from docx.opc.part import Part
from docx.oxml import parse_xml
from docx.oxml.ns import nsdecls
from docx.shared import Mm, Pt, RGBColor
from PIL import Image
from pptx import Presentation
from pptx.chart.data import CategoryChartData
from pptx.enum.chart import XL_CHART_TYPE
from pptx.oxml import parse_xml as parse_deck
from pptx.oxml.ns import nsdecls as deck_names
from pptx.util import Inches

Image.new("RGB", (40, 20), (0, 120, 120)).save("logo.png")
Image.new("RGB", (40, 30), (200, 30, 30)).save("old.png")
Image.new("RGB", (9, 9), (224, 245, 245)).save("paper.png")

def w(xml):
    return parse_xml(re.sub("^<w:[a-zA-Z]+", lambda name: f"{name[0]} {nsdecls('w')}", xml))

sheet = Document()
sheet.core_properties.title = sheet.core_properties.author = "alt"
sheet.styles["Normal"].font.name, sheet.styles["Normal"].font.size = "Georgia", Pt(12)
page = sheet.sections[0]
page.page_width, page.page_height, page.left_margin = Mm(210), Mm(297), Mm(17)
head = page.header.add_table(1, 2, Mm(170))
head.cell(0, 0).paragraphs[0].add_run().add_picture("logo.png")
head.cell(0, 1).text = "Schule am Fluss"
page.footer.paragraphs[0].text = "Erdkunde alt"
line = sheet.add_table(1, 2)
for cell, text in zip(line.rows[0].cells, ("Name:", "Klasse:")):
    cell.paragraphs[0].add_run(text).bold = True
title = sheet.add_paragraph().add_run("Das Thema alt")
title.bold, title.font.size, title.font.color.rgb = True, Pt(18), RGBColor(0, 90, 90)
def task(number, text):
    paragraph = sheet.add_paragraph(style="List Number")
    paragraph.add_run(f"Aufgabe {number}:").bold = True
    # Word splits texts like this.
    paragraph.add_run(text[:5]); paragraph.add_run(text[5:])
    return paragraph
task(1, " Nenne alt.")
sheet.add_picture("old.png")
second = sheet.add_section(WD_SECTION.CONTINUOUS)
second._sectPr.append(w('<w:cols w:num="2"/>'))
second.header.is_linked_to_previous = False
second.header.paragraphs[0].text = "Kopf alt"
marked = task(2, " Erkläre alt.")
sheet.add_comment(marked.runs, text="Notiz alt", author="alt")
marked._p.append(w('<w:ins w:id="1" w:author="alt"><w:r><w:t> neu alt</w:t></w:r></w:ins>'))
marked._p.append(w('<w:del w:id="2" w:author="alt"><w:r><w:delText> weg alt</w:delText></w:r></w:del>'))
marked._p.append(w('<w:r><w:footnoteReference w:id="2"/></w:r>'))
notes = f'<w:footnotes {nsdecls("w")}><w:footnote w:type="separator" w:id="0"><w:p/></w:footnote><w:footnote w:id="2"><w:p><w:r><w:t>Fußnote alt</w:t></w:r></w:p></w:footnote></w:footnotes>'
notes = Part(PackURI("/word/footnotes.xml"), "application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml", notes.encode(), sheet.part.package)
sheet.part.relate_to(notes, RELATIONSHIP_TYPE.FOOTNOTES)
grid = sheet.add_table(2, 2, style="Light Grid Accent 1")
for row in grid.rows:
    for cell in row.cells:
        cell.paragraphs[0].add_run("Zelle alt").font.size = Pt(15)
grid.cell(1, 1).paragraphs[0]._p.addprevious(w('<w:commentRangeStart w:id="0"/>'))
box = "<w:r><w:pict><v:shape xmlns:v='urn:schemas-microsoft-com:vml'><v:textbox><w:txbxContent><w:p><w:r><w:t>Merke: alt</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></w:r>"
sheet.element.body.sectPr.addprevious(w(f"<w:p>{box}</w:p>"))
sheet.element.body.sectPr.addprevious(w("<w:sdt><w:sdtContent><w:p><w:r><w:t>Feld alt</w:t></w:r></w:p></w:sdtContent></w:sdt>"))
line.cell(0, 1).paragraphs[0]._p.append(w(box.replace("Merke: alt", "Kasten")))
sheet.sections[0]._sectPr.append(w('<w:sectPrChange w:id="3" w:author="alt"><w:sectPr/></w:sectPrChange>'))
link = sheet.part._settings_part.relate_to("file:///C:/alt.dotx", RELATIONSHIP_TYPE.IMAGE.replace("image", "attachedTemplate"), is_external=True)
sheet.settings.element.insert(0, parse_xml(f'<w:attachedTemplate {nsdecls("w", "r")} r:id="{link}"/>'))
head.cell(0, 1)._tc.append(w('<w:commentRangeEnd w:id="0"/>'))
sheet.settings.element.append(w('<w:documentProtection w:edit="readOnly" w:enforcement="1"/>'))
sheet.save("sheet.docx")

deck = Presentation()
deck.core_properties.title = "alt"
first = deck.slides.add_slide(deck.slide_layouts[0])
first.shapes.title.text, first.placeholders[1].text = "Titel alt", "Erdkunde alt"
second = deck.slides.add_slide(deck.slide_layouts[5])
second.shapes.title.text = "Frage alt"
# Before the pictures, so that a copy of the slide numbers them in another way.
second.notes_slide.notes_text_frame.text = "Notiz alt"
def p(xml):
    return parse_deck(re.sub("^<[a-z0-9]+:[a-zA-Z]+", lambda name: f"{name[0]} {deck_names('p', 'a', 'r')}", xml))
_, picture = second.part.get_or_add_image_part("paper.png")
second._element.cSld.insert(0, p(f'<p:bg><p:bgPr><a:blipFill><a:blip r:embed="{picture}"/><a:stretch/></a:blipFill><a:effectLst/></p:bgPr></p:bg>'))
second._element.append(p('<p:timing><p:tnLst/></p:timing>'))
second.shapes.add_picture("logo.png", 0, 0)
words = second.shapes.add_textbox(0, 0, Inches(3), Inches(1)).text_frame.paragraphs[0]
bold, plain = words.add_run(), words.add_run()
bold.text, bold.font.bold, plain.text, plain.font.size = "Merke:", True, " alt", Pt(28)
second.shapes.add_picture("old.png", 0, 0)
group = second.shapes.add_group_shape()
group.shapes.add_textbox(0, 0, Inches(1), Inches(1)).text_frame.text = "Gruppe alt"
third = deck.slides.add_slide(deck.slide_layouts[5])
third.shapes.title.text = "Diagramm alt"
data = CategoryChartData(); data.categories = ["alt"]; data.add_series("alt", (1,))
third.shapes.add_group_shape().shapes.add_textbox(0, 0, 9, 9)
frame = third.shapes.add_chart(XL_CHART_TYPE.PIE, 0, 0, Inches(3), Inches(3), data)
# In a group, as the parts of a drawing that somebody has put together.
third.shapes[1]._element.append(frame._element)
third._element.set("show", "0")
deck.slide_master.shapes._spTree.append(p('<p:sp><p:nvSpPr><p:cNvPr id="99" name="x"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>Schule am Fluss</a:t></a:r></a:p></p:txBody></p:sp>'))
for xml in ('<p:custShowLst><p:custShow name="Vorführung" id="0"><p:sldLst/></p:custShow></p:custShowLst>', '<p:modifyVerifier hashData="x"/>',
            '<p:extLst><p:ext uri="{521415D9-36F7-43E2-AB2F-B90AF26B5E84}"><p14:sectionLst xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main"><p14:section name="Abschnitt" id="{0}"/></p14:sectionLst></p:ext></p:extLst>'):
    deck.element.append(p(xml))
deck.save("deck.pptx")

def as_template(path, to, kind):
    with zipfile.ZipFile(path) as given, zipfile.ZipFile(to, "w") as changed:
        for part in given.infolist():
            changed.writestr(part, given.read(part).replace(f"{kind}.main+xml".encode(), b"template.main+xml"))
as_template("sheet.docx", "sheet.dotx", "document")
as_template("deck.pptx", "deck.potx", "presentation")
`;

const LOOK_INSIDE = `
import re, zipfile
import office, template
def inside(path):
    """Where the file still has something old, and which parts it has."""
    with zipfile.ZipFile(path) as package:
        parts = {name: package.read(name).decode("utf-8", "replace") for name in package.namelist()}
    print("old in", [name for name, text in parts.items() if re.search(r"\\balt\\b", text)])
    print("pictures", sum("/media/" in name for name in parts))
    return parts
`;

const { files } = await succeed(TEMPLATES);
const using = (code, ...names) =>
  succeed(LOOK_INSIDE + code, {
    files: Object.fromEntries(names.map((name) => [name, files[name]])),
  });

function expect(output, ...lines) {
  for (const line of lines) check(output.includes(line), `${line} is missing in ${output}`);
}

Deno.test("a worksheet gets the look of an old one and nothing of its content", async () => {
  const { output } = await using(
    `
look = template.load("sheet.docx")
look.show()
print("-----")
sheet = look.start(keep=[0])
title = look.add(sheet, 1, "Der Globus")
look.add(sheet, 2, "Aufgabe 1:", " Miss\\tdie Länge.\\nSchreibe sie auf.")
task = look.add(sheet, 5, "Aufgabe 2:", " Zeichne.", " Und rechne.")
table = look.add(sheet, 6)
template.write(table.cell(0, 1), "Stadt", "Land")
print("replaced", template.replace(sheet, "Erdkunde alt", "Geografie"))
look.save(sheet, "8b/neu.docx")
parts = inside("8b/neu.docx")
office.run("docx_validate", "8b/neu.docx")
import read_text
from docx import Document
print(read_text.text("8b/neu.docx"))
new, old = Document("8b/neu.docx"), Document("sheet.docx")
page, model = new.sections[0], old.sections[0]
print("page", len(new.sections), page.page_width == model.page_width, page.left_margin == model.left_margin, "w:cols w:num" in parts["word/document.xml"])
print("font", new.styles["Normal"].font.name, new.styles["Normal"].font.size.pt)
run = new.paragraphs[0].runs[0]
print("title", run.bold, run.font.size.pt, run.font.color.rgb)
for paragraph in new.paragraphs[1:3]:
    print("task", paragraph.style.name, [(run.bold, run.text) for run in paragraph.runs])
print("table", new.tables[1].style.name, new.tables[1].cell(0, 1).paragraphs[1].runs[0].font.size.pt)
print("headers", sum(name.startswith(("word/header", "word/footer")) for name in parts), "sectPrChange" in parts["word/document.xml"])
print("links", "word/_rels/settings.xml.rels" in parts)
print("locked", "documentProtection" in parts["word/settings.xml"], "about", repr(new.core_properties.title), repr(new.core_properties.author))
`,
    "sheet.docx",
  );
  expect(
    output,
    "header: | [picture] | Schule am Fluss |\n",
    "footer: Erdkunde alt\n0 table: | Name: | Klasse: / Kasten |\n",
    '1 Normal: "Das Thema alt"\n2 List Number: "Aufgabe 1:" + "Nenne alt."\n3 Normal:  [picture]\n',
    '5 List Number: "Aufgabe 2:" + "Erkläre alt. neu alt"\n',
    "7 Normal:  [text box: Merke: alt] [picture]\n8 fixed part: Feld alt\n-----\nreplaced 1\n",
    "- text: Name:\n- text: Klasse:\n- text: Kasten\n- header: Schule am Fluss\n- pictures: 1\nold in []\npictures 1\n",
    '{"ok": true, "issues": []}',
    "Der Globus\nAufgabe 1: Miss\tdie Länge.\nSchreibe sie auf.\nAufgabe 2: Zeichne. Und rechne.\n|  | Stadt / Land |\n|  |  |",
    "Schule am Fluss |\n--- footer ---\nGeografie\n",
    "page 1 True True False\nfont Georgia 12.0\ntitle True 18.0 005A5A\n",
    "task List Number [(True, 'Aufgabe 1:'), (None, ' Miss\\tdie Länge.'), (None, '\\n'), (None, 'Schreibe sie auf.')]\n",
    "task List Number [(True, 'Aufgabe 2:'), (None, ' Zeichne.'), (None, ' Und rechne.')]\n",
    "table Light Grid Accent 1 15.0\nheaders 2 False\nlinks False\nlocked False about '' ''\n",
  );
  check(!output.includes("Kopf alt\n---"), output);
});

Deno.test("names everything old that was kept in a worksheet", async () => {
  const { output } = await using(
    `
look = template.load("sheet.docx")
sheet = look.start(keep=[1, 3, 5, 6, 7, 8])
look.save(sheet, "neu.docx")
parts = inside("neu.docx")
print("loose", [name for name in template.LOOSE + ("ins", "del") if any(f"<w:{name} " in text for part, text in parts.items() if part.endswith(".xml") and not part.endswith("notes.xml"))])
print("notes", "Fußnote" in parts["word/footnotes.xml"], "separator" in parts["word/footnotes.xml"])
print(*(template.replace(sheet, f"{old} alt", "neu") for old in ("Merke:", "Feld", "Zelle")))
template.write(sheet.paragraphs[0], ("Neues", " Thema"))
print(sheet.paragraphs[0].runs[0].font.size.pt, sheet.paragraphs[0].text)
picture = next(p for p in sheet.paragraphs if template._has_picture(p._p))
picture._p.getparent().remove(picture._p)
look.save(sheet, "neu.docx")
inside("neu.docx")
`,
    "sheet.docx",
  );
  expect(
    output,
    "- text: Das Thema alt\n- text: Aufgabe 2: Erkläre alt. neu alt\n- text: Zelle alt\n- text: Merke: alt\n- text: Feld alt\n- header: Schule am Fluss\n" +
      "- footer: Erdkunde alt\n- pictures: 2\nold in ['word/document.xml', 'word/footer1.xml']\npictures 2\n",
    "loose []\nnotes False True\n1 1 4\n18.0 Neues Thema\n",
    "- footer: Erdkunde alt\n- pictures: 1\n",
  );
  // The picture that the agent has removed is not in the file any more.
  check(output.endsWith("pictures 1\n"), output);
});

Deno.test("a presentation gets the look of an old one and nothing of its content", async () => {
  const { output } = await using(
    `
look = template.load("deck.pptx")
look.show()
print("-----")
deck = look.start(keep=[1, 0, 1])
one, title, two = deck.slides
for slide, text in ((one, "Eins"), (two, "Zwei")):
    template.write(slide.shapes.title, text)
    template.write(slide.shapes[2], ("Achtung:", " neu"), "Zeile")
    slide.shapes[3]._element.getparent().remove(slide.shapes[3]._element)
print("replaced", template.replace(deck, "Gruppe alt", "Gruppe"))
look.save(deck, "neu.pptx")
inside("neu.pptx")
template.write(title.shapes.title, "Titel")
template.write(title.shapes[1], "Geografie")
look.save(deck, "neu.pptx")
parts = inside("neu.pptx")
print("backgrounds", *(slide.part.related_part(slide._element.cSld.find(".//{*}bg//{*}blip").get(template.R + "embed")).image.size for slide in (one, two)))
print("left", [name for name in ("custShow", "modifyVerifier", "sectionLst") if name in parts["ppt/presentation.xml"]], "timing" in parts["ppt/slides/slide2.xml"])
import read_text
print(read_text.text("neu.pptx"))
for paragraph in two.shapes[2].text_frame.paragraphs:
    print([(run.font.bold, run.font.size and run.font.size.pt, run.text) for run in paragraph.runs])
deck = look.start(keep=[2])
print("hidden", deck.slides[0]._element.get("show"))
look.save(deck, "chart.pptx")
`,
    "deck.pptx",
  );
  const slide = (number, title) =>
    `--- slide ${number} ---\n${title}\n[picture]\nAchtung: neu\nZeile\nGruppe\n`;
  expect(
    output,
    "layout 0: Title Slide\n",
    'slide 1, layout "Title Only":\n  shape 0, placeholder "Title 1": Frage alt\n  shape 1, pic "Picture 2": [picture]\n',
    'shape 2, sp "TextBox 3": Merke: alt\n',
    "-----\nreplaced 2\n",
    "- slide 1: Titel alt\n- slide 1: Erdkunde alt\n- master: Schule am Fluss\n- pictures: 2\nold in ['ppt/slides/slide1.xml']\npictures 2\n",
    "- pictures: 2\nold in []\npictures 2\nbackgrounds (9, 9) (9, 9)\nleft [] False\n",
    `${slide(1, "Eins")}--- slide 2 ---\nTitel\nGeografie\n${slide(3, "Zwei")}`,
    "[(True, None, 'Achtung:'), (None, 28.0, ' neu')]\n[(True, None, 'Zeile')]\nhidden None\n",
    "- slide 0: Diagramm alt\n- slide 0: [chart]\n",
  );
});

Deno.test("prepares what the teacher adds, and refuses what the agent could not use", async () => {
  const names = ["sheet.dotx", "deck.potx", "sheet.docx", "logo.png"];
  const { output, files: made } = await using(
    `
template.prepare("sheet.dotx", "a.docx"); template.prepare("deck.potx", "a.pptx"); template.prepare("sheet.docx", "b.docx")
from docx import Document
from pptx import Presentation
print("opened", len(Document("a.docx").tables), len(Presentation("a.pptx").slides), len(Document("b.docx").tables))
whole = open("sheet.docx", "rb").read()
open("half.docx", "wb").write(whole[:len(whole) // 2])
for path, to in [("half.docx", "c.docx"), ("logo.png", "c.docx"), ("sheet.docx", "c.pptx"), ("sheet.docx", "c.odt")]:
    try:
        template.prepare(path, to)
        print("taken", path, to)
    except Exception as error:
        print("refused", path, to, type(error).__name__)
`,
    ...names,
  );
  expect(output, "opened 2 3 2\n", "refused sheet.docx c.odt ValueError\n");
  check(output.split("refused ").length === 5 && !output.includes("taken"), output);
  check("a.docx" in made && "a.pptx" in made, Object.keys(made).join());
});

Deno.test("says what is wrong with a number or a target", async () => {
  const wrong = [
    ["look.start(keep=[9])", "the template has no part 9, only 0 to 8"],
    ["look.start(keep=[-1])", "the template has no part -1"],
    ["look.add(look.start(), 9, 'a')", "the template has no part 9"],
    ["deck.start(keep=[3])", "the template has no part 3, only 0 to 2"],
    ["deck.start(keep=[2, 2])", "slide 2 has a chart and can only be kept once"],
    ["template.write(look.start(keep=[3]).paragraphs[0], 'a')", "this paragraph has a picture"],
    [
      "template.write(look.start(keep=[1]).paragraphs[0], 'a', 'b')",
      "a paragraph takes exactly one",
    ],
    [
      "cell = look.start(keep=[0]).tables[0].cell(0, 1); template.write(cell, 'a')",
      "there is no text",
    ],
    ["look.add(look.start(), 8, 'a')", "part 8 can only be kept"],
  ];
  const { output } = await using(
    `
for code in ${JSON.stringify(wrong.map(([code]) => code))}:
    look, deck = template.load("sheet.docx"), template.load("deck.pptx")
    try:
        exec(code)
        print("done")
    except ValueError as error:
        print(error)
`,
    "sheet.docx",
    "deck.pptx",
  );
  for (const [at, [code, reason]] of wrong.entries()) {
    check(output.split("\n")[at].startsWith(reason), `${code}: ${output}`);
  }
});

Deno.test("the scripts reach text boxes and groups and add nothing on their own", async () => {
  const { output } = await using(
    `
office.run("docx_edit", "replace", "sheet.docx", "--find", "Merke: alt", "--replace", "Merke: neu")
office.run("pptx_edit", "deck.pptx", "--replace-text", "Gruppe alt", "Gruppe neu", "--duplicate-slide", "1")
print("headers", sum(name.startswith("word/header") for name in inside("sheet.docx")))
inside("deck.pptx")
with zipfile.ZipFile("sheet.docx") as whole, zipfile.ZipFile("broken.docx", "w") as broken:
    for part in whole.infolist():
        if part.filename != "word/media/image1.png":
            broken.writestr(part, whole.read(part))
try:
    office.run("docx_validate", "broken.docx")
except RuntimeError as error:
    print(error)
`,
    "sheet.docx",
    "deck.pptx",
  );
  expect(
    output,
    '"replacements": 1',
    "headers 2\n",
    '"code": "dangling-rel", "detail": "word/_rels/header1.xml.rels: ',
    "docx_validate failed: 1",
  );
});
