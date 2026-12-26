import { run } from "./start.mjs";
import { check, succeed } from "./testing.mjs";

const makePdf = await Deno.readTextFile(
  new URL("../src-tauri/tests/documents/make_pdf.py", import.meta.url),
);
const MAKE = `${makePdf}
import json
import curriculum, read_text
from functools import partial
make = partial(make, "a.pdf")
def read(name="a.pdf"):
    curriculum.prepare(name, "a.json")
    return json.load(open("a.json", encoding="utf-8"))
`;

Deno.test("reads the pages of a curriculum and its bookmarks", async () => {
  const { output } = await succeed(`${MAKE}
make(["Physik", "Größen", "Kräfte"], [("Teil 1", 1, False), ("Mechanik", 2, True), ("Kräfte", 3, True), ("Optik", 3, False), ("Licht", 3, True)])
print(read())
make(["Physik"], [("Teil 1", 1, False)])
print(read())
`);
  const contents =
    "Teil 1: page 1\\n  Mechanik: page 2\\n  Kräfte: page 3\\nOptik: page 3\\n  Licht: page 3";
  check(
    output === `{'contents': '${contents}', 'pages': ['Physik', 'Größen', 'Kräfte']}\n` +
        "{'contents': '', 'pages': ['Physik']}\n",
    output,
  );
});

Deno.test("finds a printed table of contents when there are hardly any bookmarks", async () => {
  const { output } = await succeed(`${MAKE}
printed = "Inhalt\\nVorwort 3\\nMechanik ..... 4\\nOptik ..... 9\\nWärme 12\\nAkustik 20"
values = "Der Satz endet mit 7\\n" + "\\n".join(["Ein gewöhnlicher Satz."] * 9)
make(["Physik", printed, values], [("Teil 1", 1, False)])
print(read()["contents"])
make(["x"] * 15 + [printed])
print(repr(read()["contents"]))
make(["\\n".join(f"Thema {number} ..... {number}" for number in range(70))] * 15)
print(len(read()["contents"]))
`);
  check(
    output ===
      "(This stands on page 2, with the numbers that are printed on the pages.)\n" +
        "Inhalt\nVorwort 3\nMechanik ..... 4\nOptik ..... 9\nWärme 12\nAkustik 20\n''\n12000\n",
    output,
  );
});

Deno.test("reads an encrypted PDF that needs no password, and no other one", async () => {
  const { output } = await succeed(`${MAKE}
for algorithm in ["RC4-128", "AES-128", "AES-256"]:
    make(["Kräfte"], user_password="", owner_password="geheim", algorithm=algorithm)
    print(read()["pages"], repr(read_text.text("a.pdf")))
make(["Kräfte"], user_password="geheim", algorithm="AES-256")
try:
    read()
except Exception as error:
    print(type(error).__name__)
`);
  const one = "['Kräfte'] '--- page 1 ---\\nKräfte\\n(hardly any text: look at this page)'\n";
  check(output === `${one.repeat(3)}FileNotDecryptedError\n`, output);
});

Deno.test("goes on after a page that cannot be read, but not when no page can be read", async () => {
  const { output } = await succeed(`${MAKE}
from pypdf import PageObject
make(["eins", "kaputt", "drei"])
whole = PageObject.extract_text
def broken(page):
    text = whole(page)
    if words in text:
        raise ValueError("unlesbar")
    return text
PageObject.extract_text = broken
words = "kaputt"
print(read()["pages"])
words = ""
try:
    read()
except ValueError as error:
    print(error)
PageObject.extract_text = whole
make(["", ""])
print(read()["pages"])
words = "kaputt"
make(["", "kaputt"])
PageObject.extract_text = broken
print(read()["pages"])
`);
  const failed = (page) => `page ${page} cannot be read: ValueError: unlesbar\n`;
  check(
    output === `${failed(2)}['eins', '', 'drei']\n${failed(1)}${failed(2)}${failed(3)}` +
        `unlesbar\n['', '']\n${failed(2)}['', '']\n`,
    output,
  );
});

Deno.test("reads the text without signs that only a font understands", async () => {
  const { output } = await succeed(`import read_text
print(repr(read_text.clean(" \\uf0b7 e\\ufb03zient \\n\\x02Kr\\u00adaft\\u00a0F\\ud835 ")))`);
  check(output === "'• effizient\\nKraft F'\n", output);
});

Deno.test("divides a text file into parts", async () => {
  const { output } = await succeed(`${MAKE}
open("a.txt", "wb").write("Größen\\r\\n\\r\\nKräfte".encode("cp1252"))
print(read("a.txt"))
open("a.md", "w").write("\\n".join(["a" * 1000, "b" * 1000, "c" * 1000, "", "d" * 7000, "e"]))
pages = read("a.md")["pages"]
print([len(part) for part in pages], pages[0][-1], pages[-1][-3:] == "d\\ne")
open("a.txt", "w").write(" \\n ")
print(read("a.txt"))
`);
  check(
    output === "{'contents': '', 'pages': ['Größen\\n\\nKräfte']}\n" +
        "[2001, 1000, 3000, 3000, 1002] b True\n{'contents': '', 'pages': []}\n",
    output,
  );
});

Deno.test("refuses a broken PDF", async () => {
  const { error } = await run(`${MAKE}
open("a.pdf", "w").write("%PDF-1.7 kaputt")
read()`);
  check(error?.includes("PdfStreamError") || error?.includes("PdfReadError"), `${error}`);
});
