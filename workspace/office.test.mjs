import { check, succeed } from "./testing.mjs";

const read = (name) => Deno.readTextFileSync(new URL(`./office/${name}`, import.meta.url));

/** The examples from the instructions, so that the agent never learns something that does not work. */
for (
  const [name, ...contents] of [
    [
      "word.md",
      "Lage von Kairo",
      "E = (U)/(d)",
      "(v)_(0) = 2(a)_(x)s + (t)^(2)",
      "Das Klima der Erde\nBeschreibe die Karte.\n| Klimazone |  |  |",
      "| E = (U)/(d) mit U = 20 V |",
      "| Oslo | Norwegen |",
    ],
    [
      "powerpoint.md",
      "Wo liegt Berlin?",
      "s = (1)/(2)a(t)^(2)",
      "--- slide 3 ---\nDie Polargebiete\nkalt",
    ],
  ]
) {
  const examples = [...read(name).matchAll(/```python\n(.*?)```/gs)].map(([, code]) => code);
  const given = name === "word.md" ? [4, 5] : [3, 3];
  Deno.test(`the examples in ${name} work`, async () => {
    check(examples.length === given[0], `${examples.length} examples`);
    const { files, output } = await succeed(`${examples.join("\n")}
import glob, read_text
for path in sorted(glob.glob("*.docx") + glob.glob("*.pptx")):
    print(read_text.text(path))
`);
    for (const expected of contents) check(output.includes(expected), `${expected}: ${output}`);
    const documents = Object.keys(files).filter((file) => !file.endsWith(".json"));
    check(documents.length === given[1], documents.join());
  });
}

Deno.test("runs every script and reports a failure", async () => {
  const scripts = [...Deno.readDirSync(new URL("./office/", import.meta.url))]
    .map(({ name }) => name).filter((name) => /^(docx|pptx)_(?!common)/.test(name))
    .map((name) => name.replace(".py", ""));
  check(scripts.length === 11, scripts.join());
  const { output } = await succeed(`
import office
for script in ${JSON.stringify(scripts)}:
    office.run(script, "--help")
try:
    office.run("docx_validate", "missing.docx")
except Exception as error:
    print("failed", type(error).__name__)
`);
  check(output.split("usage:").length === scripts.length + 1, output);
  check(output.includes("failed"), output);
});

Deno.test("reads the text of every kind of document", async () => {
  const { output } = await succeed(`
import zipfile
from docx import Document
from openpyxl import Workbook
from PIL import Image
from pptx import Presentation
from pptx.util import Inches
from pypdf import PdfWriter
import matplotlib
matplotlib.use("agg")
import matplotlib.pyplot as plot
from formula import add_formula, frac
import read_text

Image.new("RGB", (9, 9)).save("dot.png")
sheet = Document()
sheet.add_heading("Übung", 2)
line = sheet.add_paragraph("Es gilt\\t")
add_formula(line, "E=", frac("U", "d"))
table = sheet.add_table(1, 2)
table.cell(0, 0).text, table.cell(0, 1).text = "a", "b"
sheet.add_picture("dot.png")
sheet.sections[0].header.paragraphs[0].text = "Kopf"
sheet.save("a.docx")
deck = Presentation()
slide = deck.slides.add_slide(deck.slide_layouts[5])
slide.shapes.title.text = "Titel"
box = slide.shapes.add_textbox(0, 0, Inches(3), Inches(1))
add_formula(box.text_frame.paragraphs[0], "v=", frac("s", "t"))
slide.shapes.add_picture("dot.png", 0, 0)
slide.notes_slide.notes_text_frame.text = "Notiz"
deck.save("a.pptx")
with zipfile.ZipFile("a.pptx") as source, zipfile.ZipFile("a.ppsx", "w") as show:
    for part in source.infolist():
        show.writestr(part, source.read(part).replace(b"presentationml.presentation.main", b"presentationml.slideshow.main"))
book = Workbook(); book.active.append(["x", None, 3]); book.save("a.xlsx")
plot.figure().text(0.1, 0.5, "Ein Satz auf der ersten Seite"); plot.savefig("a.pdf")
scan = PdfWriter(); scan.add_blank_page(99, 99); scan.write("scan.pdf")
with zipfile.ZipFile("a.odt", "w") as package:
    package.writestr("content.xml", '<o xmlns:t="t"><t:h>Kopf</t:h><t:p>Text <t:span>innen</t:span></t:p></o>')
open("a.txt", "wb").write("größer".encode("cp1252"))
for name in ["a.docx", "a.pptx", "a.ppsx", "a.xlsx", "a.pdf", "scan.pdf", "a.odt", "a.txt", "a.doc"]:
    print(name, repr(read_text.text(name)))
open("broken.docx", "w").write("x")
read_text.report(["a.txt", "a.doc", "broken.docx"], 3)
`);
  const slides = "'--- slide 1 ---\\nTitel\\nv=(s)/(t)\\n[picture]\\nNotes: Notiz'";
  for (
    const expected of [
      "a.docx '## Übung\\nEs gilt\\tE=(U)/(d)\\n| a | b |\\n[picture]\\n--- header ---\\nKopf'",
      `a.pptx ${slides}`,
      `a.ppsx ${slides}`,
      "a.xlsx '--- sheet Sheet ---\\n| x |  | 3 |'",
      "a.pdf '--- page 1 ---\\nEin Satz auf der ersten Seite'",
      "scan.pdf '--- page 1 ---\\n\\n(hardly any text: look at this page)'",
      "a.odt 'Kopf\\nText innen'",
      "a.txt 'größer'",
      "a.doc None",
      `[{"text": "grö", "length": 6, "problem": null}, {"text": "", "length": 0, "problem": "this kind`,
      `"problem": "the text cannot be read: `,
    ]
  ) check(output.includes(expected), `${expected} is missing in ${output}`);
});

Deno.test("reads what is special in a document and skips what nobody sees", async () => {
  const { output } = await succeed(`
import zipfile
from docx import Document
from docx.oxml import parse_xml
from docx.oxml.ns import nsdecls
from pptx import Presentation
import read_text
sheet = Document()
def add(content):
    sheet.element.body.insert(0, parse_xml(f"""<w:p {nsdecls("w")} xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
      xmlns:v="urn:schemas-microsoft-com:vml" xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
      xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">{content}</w:p>"""))
add("<w:r><w:t>vor</w:t><w:drawing><w:txbxContent><w:p><w:r><w:t>Kasten</w:t></w:r></w:p></w:txbxContent></w:drawing></w:r>")
add("<w:r><mc:AlternateContent><mc:Choice><w:t>neu</w:t></mc:Choice><mc:Fallback><w:t>alt</w:t></mc:Fallback></mc:AlternateContent></w:r>")
add("<w:del><w:r><w:delText>weg</w:delText></w:r></w:del><w:r><w:instrText>PAGE</w:instrText><w:t>da</w:t></w:r>")
add('<w:r><w:pict><v:shape><v:formulas><v:f eqn="1"/></v:formulas></v:shape></w:pict><w:drawing><c:chart/></w:drawing></w:r>')
add("<m:oMath><m:f><m:num/></m:f></m:oMath>")
sheet.save("a.docx")
deck = Presentation()
deck.slides.add_slide(deck.slide_layouts[6])._element.set("show", "0")
deck.save("a.pptx")
with zipfile.ZipFile("a.odt", "w") as package:
    package.writestr("content.xml", '<o xmlns:d="d"><d:image/></o>')
open("pdf", "w").close()
for name in ["a.docx", "a.pptx", "a.odt", "pdf"]:
    print(repr(read_text.text(name)))
`);
  const expected =
    "'()/()\\n[chart]\\nda\\nneu\\nvor\\nKasten'\n'--- slide 1 (hidden) ---'\n'[picture]'\nNone\n";
  check(output === expected, output);
});

Deno.test("keeps subfolders and leaves out links and its own scripts", async () => {
  const { files, output } = await succeed(
    `
import os
print(open("Globus/Material/a.txt").read())
os.makedirs("neu/leer"); open("neu/b.txt", "w").write("b")
open("__proto__", "w").write("p")
os.symlink("/office", "neu/link")
`,
    { files: { "Globus/Material/a.txt": new TextEncoder().encode("ä") } },
  );
  check(output === "ä\n", output);
  check(
    Object.keys(files).sort().join() === "Globus/Material/a.txt,__proto__,neu/b.txt",
    Object.keys(files),
  );
});

Deno.test("reads the headers and footers that the pages show, each once", async () => {
  const { output } = await succeed(`
from docx import Document
import read_text
def show(first, even):
    """The first and the second section have a first page of their own or not. Only the footer of its first page belongs to the
    second section, everything else comes from the first one."""
    sheet = Document()
    sheet.add_section()
    sections = sheet.sections
    sections[0].header.paragraphs[0].text = "oben"
    sections[0].footer.paragraphs[0].text = "unten"
    sections[0].first_page_header.paragraphs[0].text = "erste oben"
    sections[0].even_page_header.paragraphs[0].text = "gerade oben"
    sections[0].first_page_footer.paragraphs[0].text = "erste unten"
    sections[0].even_page_footer.paragraphs[0].text = "gerade unten"
    sections[1].first_page_footer.is_linked_to_previous = False
    sections[1].first_page_footer.paragraphs[0].text = "zweite unten"
    for section, value in zip(sections, first):
        section.different_first_page_header_footer = value
    sheet.settings.odd_and_even_pages_header_footer = even
    sheet.save("a.docx")
    print(*read_text.text("a.docx").strip().split("\\n"), sep=", ")
show([False, False], False)
show([False, False], True)
show([True, False], False)
show([False, True], False)
show([True, True], False)
`);
  const expected = [
    "--- header ---, oben, --- footer ---, unten",
    "--- header ---, oben, --- header ---, gerade oben, --- footer ---, unten, --- footer ---, gerade unten",
    "--- header ---, oben, --- header ---, erste oben, --- footer ---, unten, --- footer ---, erste unten",
    "--- header ---, oben, --- header ---, erste oben, --- footer ---, unten, --- footer ---, zweite unten",
    "--- header ---, oben, --- header ---, erste oben, --- footer ---, unten, --- footer ---, erste unten, --- footer ---, zweite unten",
    "",
  ].join("\n");
  check(output === expected, output);
});
