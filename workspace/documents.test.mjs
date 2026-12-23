import { run } from "./start.mjs";
import { check, succeed } from "./testing.mjs";

Deno.test("creates, changes and reopens Office files", async () => {
  const first = await succeed(`
import matplotlib
matplotlib.use("agg")
import matplotlib.pyplot as plot
from docx import Document
from docx.oxml import parse_xml
from pptx import Presentation
plot.plot([1.0, 2.0], [3.0, 4.0]); plot.savefig("graph.png")
deck = Presentation()
slide = deck.slides.add_slide(deck.slide_layouts[5])
slide.shapes.title.text = "Längen- und Breitengrade"
slide.shapes.add_picture("graph.png", 0, 0)
slide.shapes.add_table(2, 2, 0, 0, 999999, 999999)
deck.save("deck.pptx")
sheet = Document()
sheet.add_heading("Übung")
sheet.add_table(2, 2)
sheet.add_picture("graph.png")
sheet.add_paragraph()._p.append(parse_xml('<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:r><m:t>E=U/d</m:t></m:r></m:oMath>'))
sheet.save("sheet.docx")
`);
  const { "deck.pptx": deck, "sheet.docx": sheet } = first.files;
  const second = await succeed(
    `
from docx import Document
from pptx import Presentation
deck = Presentation("deck.pptx"); deck.slides[0].shapes.title.text += " 2"; deck.save("deck.pptx")
sheet = Document("sheet.docx"); sheet.add_paragraph("neu"); sheet.save("sheet.docx")
print(Presentation("deck.pptx").slides[0].shapes.title.text, len(Presentation("deck.pptx").slides[0].shapes))
again = Document("sheet.docx")
print(again.paragraphs[0].text, len(again.tables), len(again.inline_shapes), "E=U/d" in again.element.xml, again.paragraphs[-1].text)
`,
    { files: { "deck.pptx": deck, "sheet.docx": sheet } },
  );
  check(second.output === "Längen- und Breitengrade 2 3\nÜbung 1 1 True neu\n", second.output);
});

Deno.test("opens, changes and saves a presentation of 60 MB", async () => {
  const { files } = await succeed(`
import os
from PIL import Image
from pptx import Presentation
deck = Presentation()
for index in range(10):
    Image.frombytes("RGB", (2000, 1000), os.urandom(6_000_000)).save("noise.png")
    deck.slides.add_slide(deck.slide_layouts[6]).shapes.add_picture("noise.png", 0, 0)
deck.save("big.pptx"); os.remove("noise.png")
`);
  check(files["big.pptx"].length > 55_000_000, `only ${files["big.pptx"].length} bytes`);
  const { output } = await succeed(
    `
from pptx import Presentation
deck = Presentation("big.pptx"); deck.slides.add_slide(deck.slide_layouts[0]); deck.save("big.pptx")
print(len(Presentation("big.pptx").slides))
`,
    { files },
  );
  check(output === "11\n", output);
});

Deno.test("keeps the results when the code fails or leaves a broken link", async () => {
  const { output, error, files } = await run(`
import os
os.symlink("missing", "link")
open("kept.txt", "w").write("x")
print("before")
raise ValueError("wrong")
`);
  check(output === "before\n" && error.includes("ValueError: wrong"), `${output} ${error}`);
  check(Object.keys(files).join() === "kept.txt", Object.keys(files).join());
});

Deno.test("stops endless code", async () => {
  const { stopped } = await run("while True: pass", { seconds: 10 });
  check(stopped, "still running");
});

Deno.test("limits memory", async () => {
  const { error, output } = await run(`
blocks = []
while True:
    blocks.append(bytearray(50_000_000))
    print(len(blocks) * 50)
`);
  check(error?.includes("MemoryError"), error);
  check(Number(output.trim().split("\n").at(-1)) < 1100, output);
});
