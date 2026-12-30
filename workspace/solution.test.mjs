import { check, expect, succeed } from "./testing.mjs";

const SHEET = `
import solution, read_text
from docx import Document
from docx.shared import Mm
from formula import frac, sub
from PIL import Image

def refused(action):
    try:
        action()
    except ValueError as error:
        print("refused:", error)
    else:
        raise AssertionError("not refused")

Image.new("RGB", (400, 200), "white").save("old.png")
Image.new("RGB", (400, 200), "red").save("new.png")
Image.new("RGB", (300, 200), "red").save("other.png")
sheet = Document()
sheet.add_paragraph("Name: __________")
sheet.add_paragraph("Nenne einen Grund.")
solution.add_lines(sheet, 2)
sheet.add_paragraph("Berechne.")
solution.add_lines(sheet, 1, height_mm=11)
gaps = sheet.add_paragraph("Kairo liegt bei ____")
# Word splits texts like this.
gaps.add_run("____________").bold = True
gaps.add_run(" Breite, ................ Länge.")
sheet.add_paragraph("Beschreibe die Karte.")
for _ in range(2):
    sheet.add_paragraph("_" * 60)
sheet.add_paragraph("Berlin: ☐ wahr ☐ falsch")
sheet.add_paragraph("Rom: wahr ☐ falsch ☐")
table = sheet.add_table(2, 2, style="Table Grid")
table.cell(0, 0).text = "Stadt"
table.cell(1, 0).text = "Oslo"
table.rows[1].height = Mm(6)
sheet.add_picture("old.png", width=Mm(80))
sheet.save("Blatt.docx")
`;

const { files } = await succeed(SHEET);
const PREPARED = SHEET.slice(0, SHEET.indexOf('Image.new("RGB"'));
const using = async (code) => (await succeed(PREPARED + code, { files })).output;

Deno.test("fills in every kind of room and keeps the rest of the sheet", async () => {
  const output = await using(`
filled = solution.load("Blatt.docx")
filled.lines("Nenne einen Grund.", "Die Erde dreht sich an jedem Tag ein Mal um sich selbst, und deshalb wird es am Morgen hell und am Abend dunkel.")
filled.lines("Berechne.", ("E = ", frac("U", "d")))
filled.gaps("Kairo liegt bei ____ Breite, ..... Länge.", "30° N", [("x = ", sub("x", "0"))])
filled.lines("Beschreibe die Karte.", "Man sieht den Nil.\\nEr fließt nach Norden.")
filled.tick("Berlin: ☐ wahr ☐ falsch", "falsch")
filled.tick("Rom: wahr ☐ falsch ☐", "wahr")
filled.write(filled.table("Oslo").cell(1, 1), "Norwegen")
filled.picture("old.png", "new.png")
filled.save("Lösung.docx")
import office
office.run("docx_validate", "Lösung.docx")
print(read_text.text("Lösung.docx"))
new, old = Document("Lösung.docx"), Document("Blatt.docx")
print("blocks", len(new.element.body) == len(old.element.body), "heights", [row.height for row in new.tables[0].rows] == [row.height for row in old.tables[0].rows])
runs = {run.text: run for table in new.tables[:1] for p in table._cells for run in p.paragraphs[0].runs}
print("own look", {(str(run.font.color.rgb), run.italic) for run in runs.values()})
gap = next(p for p in new.paragraphs if p.text.startswith("Kairo"))
print("gap", [(run.text, run.bold, run.underline) for run in gap.runs][:3])
print("pictures", [part.blob == open("new.png", "rb").read() for part in new.part.package.iter_parts() if "/media/" in str(part.partname)])
print("sheet untouched", "Lösung" not in read_text.text("Blatt.docx"))
`);
  expect(
    output,
    "Still empty, which is right only for the name, the date and the like:\n- Name: __________\n{",
    '{"ok": true, "issues": []}',
    "deshalb wird es am |\n| Morgen hell und am Abend dunkel. |\n",
    "| \u200bE = (U)/(d) |\n",
    "Man\u00a0sieht\u00a0den\u00a0Nil._",
    "\nEr\u00a0fließt\u00a0nach\u00a0Norden._",
    "Berlin: ☐ wahr ☑ falsch\nRom: wahr ☑ falsch ☐\n",
    "| Oslo | Norwegen |",
    "--- header ---",
    "\nLösung\n",
    "blocks True heights True\nown look {('C00000', True)}\n",
    "gap [('Kairo liegt bei ', None, None), ('30°\\xa0N', None, True), ('_",
    "pictures [True]\nsheet untouched True\n",
  );
});

Deno.test("refuses what would move the sheet or hide an answer", async () => {
  const output = await using(`
filled = solution.load("Blatt.docx")
long = "Das ist eine viel zu lange Antwort für diesen Platz. " * 5
refused(lambda: filled.lines("Nenne einen Grund.", long))
refused(lambda: filled.lines("Nenne einen Grund.", "M" * 90))
refused(lambda: filled.lines("Nenne einen Grund.", frac("U", "d")))
refused(lambda: filled.lines("Beschreibe die Karte.", frac("U", "d")))
refused(lambda: filled.lines("Beschreibe die Karte.", long))
refused(lambda: filled.gaps("Kairo liegt bei ____ Breite, ..... Länge.", "30° N"))
refused(lambda: filled.gaps("Kairo liegt bei ____ Breite, ..... Länge.", "30° nördlich vom Äquator", "x"))
refused(lambda: filled.write(filled.table("Oslo").cell(1, 1), long))
refused(lambda: filled.tick("Berlin: ☐ wahr ☐ falsch"))
refused(lambda: filled.tick("Berlin: ☐ wahr ☐ falsch", "wahr oder"))
refused(lambda: filled.table("Berlin: ☐ wahr ☐ falsch"))
refused(lambda: filled.lines("Ber", "x"))
refused(lambda: filled.lines("Wien", "x"))
refused(lambda: filled.lines("Oslo", "x"))
refused(lambda: filled.picture("old.png", "other.png"))
refused(lambda: filled.picture("new.png", "old.png"))
refused(lambda: filled.picture("old.png", "old.png"))
refused(lambda: filled.write(filled.table("Oslo").cell(1, 1), frac("U", "d")))
refused(lambda: filled.write(filled.table("Oslo").cell(0, 1), frac("U", "d")))
refused(lambda: filled.save("/work/Blatt.docx"))
filled.lines("Nenne einen Grund.", "Ja.")
filled.lines("Beschreibe die Karte.", "Nur eine Zeile.")
refused(lambda: filled.lines("Beschreibe die Karte.", "Noch eine."))
refused(lambda: filled.lines("Nenne einen Grund.", "Nein."))
filled.save("Lösung.docx")
print("lines left", read_text.text("Lösung.docx").count("_" * 60))
print("nothing else", read_text.text("Lösung.docx").count("☑"), "zu lange" in read_text.text("Lösung.docx"))
print("no gap is half filled", "bei ________________ Breite, ................ Länge." in read_text.text("Lösung.docx"))
`);
  expect(
    output,
    "the answer needs 3 lines and there is room for 2",
    "a part of the answer is wider than its line",
    "a fraction needs a line or a row of 11 mm, and this one has 9 mm",
    "a fraction needs a line or a row of 11 mm, and this one has 6 mm",
    "a fraction needs a line or a row of 11 mm, and this one has no fixed height",
    "„Ber“ is only a part of „Berechne.“: give the whole text",
    "are the same picture",
    "no gap is half filled True",
    "- Kairo liegt bei",
    "a fraction is higher than this line",
    "there are 2 gaps and 1 answers",
    "2 boxes could be meant",
    "0 boxes could be meant",
    "„Berlin: ☐ wahr ☐ falsch“ is not in a table",
    "„Wien“ does not stand on the sheet like this",
    "between „Oslo“ and the next lines stands „[picture]“",
    "the pictures have different proportions",
    "new.png is 0 times on the sheet",
    "a file of its own",
    "have an answer already",
    "- the lines after: Berechne.",
    "lines left 1\n",
    "nothing else 0 False",
  );
  const empty = output.slice(output.indexOf("Still empty"), output.indexOf("lines left"));
  check(!empty.includes("- ____"), empty);
});

Deno.test("fills the sheet again after the teacher has changed it", async () => {
  const output = await using(`
sheet = Document("Blatt.docx")
sheet.paragraphs[1].insert_paragraph_before("Neu von der Lehrkraft.")
row = sheet.tables[0].rows[1]._tr
row.addnext(__import__("copy").deepcopy(row))
sheet.save("Blatt.docx")
filled = solution.load("Blatt.docx", title="Erwartungshorizont")
filled.lines("Nenne einen Grund.", "eins\\nzwei\\ndrei")
filled.save("Lösung.docx")
print(read_text.text("Lösung.docx"))
`);
  expect(
    output,
    "Neu von der Lehrkraft.\nNenne einen Grund.\n| eins |\n| zwei |\n| drei |\n",
    "\nErwartungshorizont",
  );
});

Deno.test("keeps the header of the sheet and makes lines in cells", async () => {
  const output = await using(`
sheet = Document()
page = sheet.sections[0]
page.different_first_page_header_footer = True
page.first_page_header.paragraphs[0].text = "Schule am Fluss"
table = sheet.add_table(1, 2)
table.cell(0, 0).text = "Links"
inner = solution.add_lines(table.cell(0, 0), 2)
print("narrow", inner._tbl.tblGrid.gridCol_lst[0].w < table.cell(0, 0).width)
sheet.save("Blatt.docx")
filled = solution.load("Blatt.docx")
filled.lines("Links", "kurz")
filled.save("Lösung.docx")
text = read_text.text("Lösung.docx")
print("marks", text.count("Lösung"), "Schule am Fluss" in text, "kurz" in text)
`);
  expect(output, "narrow True\n", "marks 2 True True\n");
});

Deno.test("writes into cells as they are in files of teachers", async () => {
  const output = await using(`
from docx.oxml.ns import qn
sheet = Document()
table = sheet.add_table(1, 3, style="Table Grid")
first, second, third = table.rows[0].cells
first.text = "Länge:"
third.text = "3 "
for _ in range(2):
    second.add_paragraph()
# Word writes widths like this when a table fits itself to its content.
for cell in (first, second, third):
    cell._tc.tcPr.find(qn("w:tcW")).set(qn("w:type"), "auto")
print("no width", second.width)
sheet.save("Blatt.docx")
filled = solution.load("Blatt.docx")
first, second, third = filled.table("Länge:").rows[0].cells
filled.write(first, "5 cm")
filled.write(third, "4")
refused(lambda: filled.write(first, " und noch viel mehr als hier Platz hat" * 5))
grid = first._tc.getparent().getparent().tblGrid
columns = list(grid)
for column in columns:
    grid.remove(column)
refused(lambda: filled.write(second, "x"))
grid.extend(columns)
filled.write(second, "Die Erde dreht sich um sich selbst und um die Sonne.")
filled.save("Lösung.docx")
second = Document("Lösung.docx").tables[0].cell(0, 1)
print("cell", len(second.paragraphs), second.paragraphs[0].text.count("\\n"))
print(read_text.text("Lösung.docx"))
`);
  expect(
    output,
    "no width None\n",
    "refused: the answer needs",
    "does not say how wide this cell is",
    " | 3 4 |",
    "cell 1 2\n",
    "| Länge: 5 cm | Die Erde dreht sich um",
  );
});

Deno.test("makes lines as wide as a column, and forgets other formats of an old picture", async () => {
  const output = await using(`
from docx.oxml import parse_xml
from docx.oxml.ns import nsdecls, qn
sheet = Document()
whole = solution.add_lines(sheet, 1)._tbl.tblGrid.gridCol_lst[0].w
columns = sheet.sections[0]._sectPr.find(qn("w:cols"))
columns.set(qn("w:num"), "2")
half = solution.add_lines(sheet, 1)._tbl.tblGrid.gridCol_lst[0].w
print("columns", half * 2 + 720 * 635 == whole)
sheet.add_picture("old.png")
[blip] = sheet.element.body.iter(qn("a:blip"))
blip.append(parse_xml(f"<a:extLst {nsdecls('a')}/>"))
sheet.save("Blatt.docx")
filled = solution.load("Blatt.docx")
filled.picture("old.png", "new.png")
print("other formats", len(list(filled.document.element.body.iter(qn("a:extLst")))))
`);
  expect(output, "columns True\n", "other formats 0\n");
});

Deno.test("never writes an answer below another task", async () => {
  const output = await using(`
from docx.oxml import parse_xml
from docx.oxml.ns import nsdecls
from formula import add_formula
sheet = Document()
sheet.add_paragraph("1. Berechne 4 + 3.")
sheet.add_paragraph("2. Berechne 8 + 5.")
solution.add_lines(sheet, 1)
sheet.add_paragraph("3. Nenne die Breite.")
sheet.add_paragraph("4. Kairo liegt bei ____________ Breite.")
sheet.add_paragraph("5. Nenne die Hauptstadt.")
sheet.add_paragraph("6. Hauptstadt von Norwegen: ____________")
sheet.add_paragraph("7. Löse die Gleichung.")
add_formula(sheet.add_paragraph(), "x + 1 = 3")
solution.add_lines(sheet, 1)
sheet.add_paragraph("8. Erkläre den Satz.")
sheet.add_paragraph("Antwort: ________________________")
sheet.add_paragraph("9. Lies den Text.")
sheet.add_paragraph("Nenne dann einen Grund.")
sheet.add_picture("old.png", width=Mm(40))
# A word in a drawing.
sheet.paragraphs[-1].add_run()._r.append(parse_xml(f'<w:pict {nsdecls("w")} xmlns:v="urn:schemas-microsoft-com:vml"><v:shape><v:textbox><w:txbxContent><w:p><w:r><w:t>Nordpol</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict>'))
solution.add_lines(sheet, 1)
table = sheet.add_table(2, 2)
table.cell(0, 0).text, table.cell(0, 1).text = "Vorteil", "Nachteil"
for cell in table.rows[1].cells:
    solution.add_lines(cell, 1)
sheet.save("Aufgaben.docx")
filled = solution.load("Aufgaben.docx")
filled.gaps("4. Kairo liegt bei ____ Breite.", "30°")
refused(lambda: filled.lines("1. Berechne 4 + 3.", "7"))
filled.lines("2. Berechne 8 + 5.", "13")
refused(lambda: filled.lines("1. Berechne 4 + 3.", "7"))
refused(lambda: filled.lines("2. Berechne 8 + 5.", "14"))
refused(lambda: filled.lines("3. Nenne die Breite.", "30° N"))
refused(lambda: filled.lines("5. Nenne die Hauptstadt.", "Oslo"))
refused(lambda: filled.gaps("4. Kairo liegt bei ____ Breite.", "31°"))
refused(lambda: filled.lines("4. Kairo liegt bei ____ Breite.", "31°"))
refused(lambda: filled.lines("7. Löse die Gleichung.", "2"))
filled.lines("8. Erkläre den Satz.", "Er stimmt.")
refused(lambda: filled.lines("8. Erkläre den Satz.", "Nein."))
refused(lambda: filled.gaps("Antwort: ____", "Nein."))
refused(lambda: filled.lines("9. Lies den Text.", "Eis."))
filled.lines("9. Lies den Text.\\nNenne dann einen Grund.\\n[picture]", "Eis.")
refused(lambda: filled.lines("Vorteil", "gut"))
refused(lambda: filled.lines("Nachteil", "teuer"))
cells = filled.table("Vorteil").rows[1].cells
filled.lines(cells[0], "gut")
filled.lines(cells[1], "teuer")
filled.save("Lösung.docx")
print(read_text.text("Lösung.docx"))
`);
  expect(
    output,
    "between „1. Berechne 4 + 3.“ and the next lines stands „2. Berechne 8 + 5.“, which can be a task of its own",
    "the lines after „2. Berechne 8 + 5.“ have an answer already",
    "between „3. Nenne die Breite.“ and the next lines stands „4. Kairo liegt bei Breite.“",
    "between „5. Nenne die Hauptstadt.“ and the next lines stands „6. Hauptstadt von Norwegen:“",
    "„4. Kairo liegt bei 30°________ Breite.“ has an answer already",
    "the lines after „4. Kairo liegt bei ____ Breite.“ have an answer already",
    "between „7. Löse die Gleichung.“ and the next lines stands „x + 1 = 3“",
    "the lines after „8. Erkläre den Satz.“ have an answer already",
    "between „9. Lies den Text.“ and the next lines stands „Nenne dann einen Grund.“",
    "between „Vorteil“ and the next lines stands „Nachteil“",
    "the next lines after „Nachteil“ are in another row and column",
    "2. Berechne 8 + 5.\n| 13 |\n",
    "4. Kairo liegt bei 30°_",
    "Norwegen: ____________\n",
    "Antwort: Er\u00a0stimmt.",
    "| Eis. |",
    "| | gut | | | teuer | |",
  );
});

Deno.test("refuses an answer without a visible sign", async () => {
  const output = await using(`
filled = solution.load("Blatt.docx")
cell = filled.table("Oslo").cell(1, 1)
for empty in ([], [""], ["   "], ["\\u200b"], ["\\u00a0\\n"], [("", " ")], [frac("", "")]):
    refused(lambda: filled.lines("Nenne einen Grund.", *empty))
    refused(lambda: filled.write(cell, *empty))
    refused(lambda: filled.gaps("Kairo liegt bei ____ Breite, ..... Länge.", empty, "x"))
filled.save("leer.docx")
print("unchanged", [p.text for p in Document("leer.docx").paragraphs] == [p.text for p in Document("Blatt.docx").paragraphs])
filled.lines("Nenne einen Grund.", "0")
filled.lines("Berechne.", frac("U", "d"))
filled.gaps("Kairo liegt bei ____ Breite, ..... Länge.", "0,0", [sub("x", "0")])
filled.write(cell, "0")
filled.save("Lösung.docx")
print(read_text.text("Lösung.docx"))
`);
  check(output.split("refused: this answer is empty").length === 22, output);
  const [empty, whole] = output.split("unchanged True");
  expect(empty, "- the lines after: Nenne einen Grund.", "- Kairo liegt bei");
  expect(whole, "Still empty", "| 0 |", "bei 0,0", "| Oslo | 0 |", "(U)/(d)");
  check(!whole.includes("the lines after"), whole);
});

Deno.test("finds the room that belongs to these words", async () => {
  const output = await using(`
sheet = Document()
sheet.add_paragraph("1. Kairo liegt bei ____________ Breite. Begründe.")
solution.add_lines(sheet, 1)
sheet.add_paragraph("2. Nenne Gründe: ____________")
sheet.add_paragraph("_" * 60 + "\u200b")
sheet.add_paragraph("3. Beschreibe die Karte.")
sheet.add_paragraph("_" * 60 + "\u200b")
table = sheet.add_table(3, 3)
table.cell(0, 0).text = "Links"
for column in (1, 2):
    table.cell(0, column).text = "_" * 12
table.cell(1, 1).text = "Oben"
table.cell(2, 0).text = " "
table.cell(2, 1).text = "_" * 12
table.cell(2, 2).text = "Unten"
solution.add_lines(sheet, 1)
sheet.add_paragraph("Antwort: ____________")
sheet.save("Räume.docx")
filled = solution.load("Räume.docx")
filled.lines("1. Kairo liegt bei ____ Breite. Begründe.", "Wegen der Karte.")
refused(lambda: filled.lines("1. Kairo liegt bei ____ Breite. Begründe.", "x"))
filled.gaps("1. Kairo liegt bei ____ Breite. Begründe.", "30°")
filled.lines("2. Nenne Gründe: ____", "Eis\\nWind")
filled.lines("3. Beschreibe die Karte.", "Man sieht den Nil.")
filled.lines("Links", "a" * 10)
# Nothing is left of this gap.
first = filled.table("Links").cell(0, 1)
refused(lambda: filled.lines(first, "b"))
filled.lines("Oben", "c")
filled.lines("Unten", "d")
filled.lines("Antwort: ____", "e")
refused(lambda: filled.lines("Antwort: ____", "f"))
filled.save("Lösung.docx")
print(read_text.text("Lösung.docx").replace("\u00a0", " "))
`);
  expect(
    output,
    "refused: the lines after „1. Kairo liegt bei ____ Breite. Begründe.“ have an answer already",
    "refused: the lines after „aaaaaaaaaa“ have an answer already",
    "1. Kairo liegt bei 30°________ Breite. Begründe.\n| Wegen der Karte. |\n",
    "2. Nenne Gründe: Eis",
    "\nWind____",
    "\nMan sieht den Nil.____",
    "| Links | aaaaaaaaaa | ____________ |",
    "| c___________ | Unten |",
    "\n| d |\n",
    "Antwort: e____",
    "refused: the lines after „Antwort: ____“ have an answer already",
  );
  check(output.split("have an answer already").length === 4, output);
});

Deno.test("a picture or a new line can begin another task", async () => {
  const output = await using(`
sheet = Document()
sheet.add_paragraph("1. Berechne 4 + 3.")
sheet.add_picture("old.png", width=Mm(40))
solution.add_lines(sheet, 1)
sheet.add_paragraph("3. Berechne 1 + 1.\\n4. Berechne 2 + 7.")
solution.add_lines(sheet, 1)
sheet.add_paragraph("5. Beschreibe das Bild.").add_run().add_picture("old.png", width=Mm(40))
solution.add_lines(sheet, 1)
sheet.add_heading("Aufgabe 6", 1)
sheet.add_paragraph("Begründe.")
solution.add_lines(sheet, 1)
sheet.add_heading("Aufgabe 7", 1)
sheet.add_paragraph("Begründe.")
solution.add_lines(sheet, 1)
sheet.add_paragraph("8. Berechne 6 + 6.")
sheet.save("Bilder.docx")
filled = solution.load("Bilder.docx")
refused(lambda: filled.lines("1. Berechne 4 + 3.", "7"))
refused(lambda: filled.lines("3. Berechne 1 + 1.", "2"))
refused(lambda: filled.lines("5. Beschreibe das Bild.", "Weiß."))
refused(lambda: filled.lines("Begründe.", "Darum."))
refused(lambda: filled.lines("8. Berechne 6 + 6.", "12"))
refused(lambda: filled.lines("", "x"))
filled.lines("1. Berechne 4 + 3.\\n[picture]", "7")
filled.lines("3. Berechne 1 + 1.\\n4. Berechne 2 + 7.", "2 und 9")
filled.lines("5. Beschreibe das Bild.[picture]", "Weiß.")
filled.lines("# Aufgabe 6\\nBegründe.", "sechs")
filled.lines("Aufgabe 7\\nBegründe.", "sieben")
filled.save("Lösung.docx")
print(read_text.text("Lösung.docx"))
`);
  expect(
    output,
    "between „1. Berechne 4 + 3.“ and the next lines stands „[picture]“, which can be a task of its own",
    "„3. Berechne 1 + 1.“ is only a part of „3. Berechne 1 + 1. 4. Berechne 2 + 7.“",
    "„5. Beschreibe das Bild.“ is only a part of „5. Beschreibe das Bild.[picture]“",
    "„Begründe.“ stands 2 times on the sheet: take the text before it as well",
    "after „8. Berechne 6 + 6.“ there are no lines",
    "refused: „“ does not stand on the sheet",
    "[picture]\n| 7 |\n",
    "| 2 und 9 |",
    "| Weiß. |",
    "# Aufgabe 6\nBegründe.\n| sechs |",
    "# Aufgabe 7\nBegründe.\n| sieben |",
  );
});

Deno.test("a picture with a gap is a task of its own, and one in a drawing stands beside the text", async () => {
  const output = await using(`
import copy
from docx.oxml import parse_xml
from docx.oxml.ns import nsdecls
def beside(paragraph, inner):
    box = parse_xml(f'<w:pict {nsdecls("w")} xmlns:v="urn:schemas-microsoft-com:vml"><v:shape><v:textbox><w:txbxContent/></v:textbox></v:shape></w:pict>')
    next(box.iter("{*}txbxContent")).append(inner)
    paragraph.add_run()._r.append(box)
sheet = Document()
sheet.add_paragraph("1. Berechne 4 + 3.")
sheet.add_picture("old.png", width=Mm(40))
sheet.paragraphs[-1].add_run(" ____________")
sheet.add_paragraph("2. Berechne 8 + 5.")
sheet.add_paragraph("____________")
sheet.add_picture("old.png", width=Mm(40))
sheet.paragraphs[-1].add_run(" ____________")
picture = copy.deepcopy(sheet.paragraphs[-1].runs[0]._r)
sheet.add_paragraph("3. Lies die Karte.")
beside(sheet.paragraphs[-1], parse_xml(f'<w:p {nsdecls("w")}><w:r><w:t>Nordpol</w:t></w:r></w:p>'))
sheet.add_paragraph("Nenne\u00ad den Pol.")
holder = parse_xml(f'<w:p {nsdecls("w")}/>')
holder.append(picture)
beside(sheet.paragraphs[-1], holder)
solution.add_lines(sheet, 1)
sheet.save("Lücken.docx")
filled = solution.load("Lücken.docx")
refused(lambda: filled.lines("1. Berechne 4 + 3.", "7"))
refused(lambda: filled.lines("2. Berechne 8 + 5.", "eins\\nzwei"))
filled.lines("2. Berechne 8 + 5.", "13")
filled.lines("3. Lies die Karte.\\nNenne den Pol.", "Norden")
filled.save("Lösung.docx")
print(read_text.text("Lösung.docx"))
`);
  expect(
    output,
    "between „1. Berechne 4 + 3.“ and the next lines stands „[picture]“",
    "refused: the answer needs 2 lines and there is room for 1",
    "[picture] ____________\n2. Berechne 8 + 5.\n13",
    "| Norden |",
  );
  check(output.split("[picture] ____________").length === 3, output);
});

Deno.test("refuses an old answer when its task has changed", async () => {
  const output = await using(`
from formula import add_formula
def make(value, formula, gap, box, bold=False):
    sheet = Document()
    sheet.add_paragraph(f"1. Berechne {value}.").runs[0].bold = bold
    solution.add_lines(sheet, 1)
    add_formula(sheet.add_paragraph("2. Berechne: "), frac(formula, "2"))
    solution.add_lines(sheet, 1)
    sheet.add_paragraph(f"3. {gap} + 1 = ________")
    sheet.add_paragraph(f"4. {box} ist eine Primzahl. ☐ wahr ☐ falsch")
    sheet.save("Aufgaben.docx")
    return solution.load("Aufgaben.docx")
def answers(filled):
    return [
        lambda: filled.lines("1. Berechne 4 + 3.", "7"),
        lambda: filled.lines("2. Berechne: (8)/(2)", "4"),
        lambda: filled.gaps("3. 5 + 1 = ____", "6"),
        lambda: filled.tick("4. 7 ist eine Primzahl. ☐ wahr ☐ falsch", "wahr"),
    ]
for answer in answers(make("8 + 5", "6", "9", "8")):
    refused(answer)
for bold in (False, True):
    filled = make("4 + 3", "8", "5", "7", bold)
    for answer in answers(filled):
        answer()
    filled.save("Lösung.docx")
    print(read_text.text("Lösung.docx"))
`);
  check(output.split("refused: „").length === 5, output);
  check(output.split("if the task has changed, solve it again").length === 5, output);
  check(output.split("| 7 |").length === 3 && output.split("| 4 |").length === 3, output);
  expect(output, "3. 5 + 1 = 6_", "☑ wahr ☐ falsch");
});
