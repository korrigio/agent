import { run } from "./start.mjs";
import { check, succeed } from "./testing.mjs";

const makePdf = await Deno.readTextFile(
  new URL("../src-tauri/tests/documents/make_pdf.py", import.meta.url),
);
const MAKE = `${makePdf}
import json, os
import read_text
from docx import Document
from pptx import Presentation
def deck(path, *slides):
    deck = Presentation()
    for title, notes in slides:
        slide = deck.slides.add_slide(deck.slide_layouts[5])
        slide.shapes.title.text = title
        if notes: slide.notes_slide.notes_text_frame.text = notes
    deck.save(path)
def sheet(path, *lines):
    sheet = Document()
    for line in lines: sheet.add_paragraph(line)
    sheet.save(path)
`;
/** What the last line says, for each file: unit, parts, parts without text, cut, unreadable. */
const read = (output) =>
  JSON.parse(output.trim().split("\n").at(-1)).map((
    file,
  ) => [file.unit, file.parts, file.without_text, file.is_cut, file.is_unreadable]);
const isSame = (found, expected) =>
  check(JSON.stringify(found) === JSON.stringify(expected), JSON.stringify(found));

Deno.test("reads files for the search, with pages and slides only where they are known", async () => {
  const { output, files } = await succeed(`${MAKE}
make("a.pdf", ["Die Integralrechnung beginnt hier.", ""])
make("scan.pdf", ["", "3"])
make("zu.pdf", ["geheim"], user_password="geheim", algorithm="AES-256")
deck("b.pptx", ("Längengrade", "Globus zeigen"), ("", ""))
sheet("c.docx", "Inte\\u00adgral", "Seite 7")
sheet("leer.docx")
open("kaputt.docx", "w").write("kein Word")
open("d.txt", "w").write("Übung")
read_text.report_for_search(["a.pdf", "scan.pdf", "zu.pdf", "b.pptx", "c.docx", "leer.docx", "kaputt.docx", "d.txt"], 1000, 60)
`);
  isSame(read(output), [
    ["page", ["Die Integralrechnung beginnt hier.", ""], 1, false, false],
    ["page", ["", "3"], 2, false, false],
    [null, [], 0, false, true],
    ["slide", ["Längengrade\nNotes: Globus zeigen", ""], 1, false, false],
    [null, ["Integral\nSeite 7"], 0, false, false],
    [null, [""], 1, false, false],
    [null, [], 0, false, true],
    [null, ["Übung"], 0, false, false],
  ]);
  check(Object.keys(files).length === 0, Object.keys(files).join());
});

Deno.test("cuts long texts, and leaves files for the next time when it takes too long", async () => {
  const { output, files } = await succeed(`${MAKE}
make("a.pdf", ["Integral und noch viel mehr", "Integral"])
open("b.txt", "w").write("b")
read_text.report_for_search(["a.pdf", "b.txt"], 8, -1)
`);
  isSame(read(output), [["page", ["Integral", ""], 1, true, false]]);
  check(Object.keys(files).length === 0, Object.keys(files).join());
});

Deno.test("a lack of memory is no fault of the file or of its page", async () => {
  for (const call of ["report_for_search(['a.pdf', 'b.txt'], 100, 60)", "report(['a.pdf'], 100)"]) {
    const { error, files } = await run(`${MAKE}
from pypdf import PageObject
make("a.pdf", ["eins", "zwei"])
open("b.txt", "w").write("b")
known = PageObject.extract_text
def extract(page, *rest, **more):
    if "zwei" in (text := known(page, *rest, **more)): raise MemoryError
    return text
PageObject.extract_text = extract
read_text.${call}
`);
    check(error?.includes("MemoryError"), `${call}: ${error}`);
    if (call.startsWith("report_for")) {
      check(Object.keys(files).length === 0, Object.keys(files).join());
    }
  }
});
