import { check, expect, succeed } from "./testing.mjs";

/** Reads every part of a package, also of those inside it, and every object of a PDF. */
const READ = `
import io, os, zipfile, nameless
from pypdf import PdfReader

def everything(content):
    with zipfile.ZipFile(io.BytesIO(content)) as package:
        for name in package.namelist():
            inside = package.read(name)
            yield name.encode()
            yield inside
            if inside.startswith(b"PK"):
                yield from everything(inside)

def places(path):
    content = open(path, "rb").read()
    return [part[:60] for part in everything(content) if b"GEHEIM" in part]
`;

Deno.test("takes the names out of Office files, and everything else stays", async () => {
  const { output } = await succeed(`${READ}
import re, struct
from docx import Document
from docx.oxml import parse_xml
from docx.oxml.ns import nsdecls
from openpyxl import Workbook, load_workbook
from openpyxl.comments import Comment
from PIL import Image
from pptx import Presentation
from pptx.util import Inches

photo = Image.new("RGB", (40, 20), (200, 30, 30))
exif = Image.Exif()
exif[0x0112], exif[0x013b] = 6, "GEHEIM"
photo.save("foto.jpg", exif=exif, comment=b"GEHEIM")

book = Workbook()
book.active["A1"], book.active["A1"].comment = "Tabelle", Comment("Gut", "GEHEIM")
book.properties.creator = "GEHEIM"
book.save("tabelle.xlsx")

sheet = Document()
about = sheet.core_properties
about.author = about.last_modified_by = about.title = "GEHEIM"
paragraph = sheet.add_paragraph("Aufgabe 1")
paragraph.add_run().add_picture("foto.jpg")
sheet.add_comment(paragraph.runs[0], text="Notiz", author="GEHEIM", initials="GEHEIM")
paragraph._p.append(parse_xml(f'<w:ins {nsdecls("w")} w:id="9" w:author="GEHEIM"><w:r><w:t>neu</w:t></w:r></w:ins>'))
paragraph._p.append(parse_xml(f'<w:r {nsdecls("w")}><w:instrText> INCLUDEPICTURE "C:\\\\\\\\Users\\\\\\\\GEHEIM\\\\\\\\bild.png" </w:instrText></w:r>'))
picture = next(one for one in sheet.element.iter() if one.tag.endswith("}docPr"))
picture.set("descr", "C:\\\\Users\\\\GEHEIM\\\\bild.png")
sheet.part.relate_to("file:///C:/Users/GEHEIM/Normal.dotm", "http://x/attachedTemplate", is_external=True)
sheet.part.relate_to("https://example.org/home/Seite/", "http://x/hyperlink", is_external=True)
sheet.save("roh.docx")
with zipfile.ZipFile("roh.docx") as old, zipfile.ZipFile("blatt.docx", "w", zipfile.ZIP_DEFLATED) as new:
    for name in old.namelist():
        content = old.read(name)
        if name == "docProps/app.xml":
            content = re.sub(b"(<Properties[^>]*>)", rb"\\1<Company>GEHEIM</Company>", content)
        new.writestr(name, content)
    new.write("tabelle.xlsx", "word/embeddings/tabelle.xlsx")
    new.writestr("word/people.xml", '<w15:people xmlns:w15="http://x/2012/wordml"><w15:person w15:author="GEHEIM"/></w15:people>')

deck = Presentation()
deck.core_properties.author = "GEHEIM"
slide = deck.slides.add_slide(deck.slide_layouts[5])
slide.shapes.title.text = "Der Globus"
slide.shapes.add_picture("foto.jpg", 0, 0, Inches(2))
deck.save("roh.pptx")
with zipfile.ZipFile("roh.pptx") as old, zipfile.ZipFile("folien.pptx", "w") as new:
    for name in old.namelist():
        new.writestr(name, old.read(name))
    new.writestr("ppt/commentAuthors.xml", '<p:cmAuthorLst xmlns:p="urn:p"><p:cmAuthor id="0" name="GEHEIM" initials="GEHEIM"/></p:cmAuthorLst>')
    new.writestr("ppt/authors.xml", '<a:authorLst xmlns:a="urn:a"><a:author id="{1}" name="GEHEIM" userId="S::GEHEIM" providerId="AD"/></a:authorLst>')
    new.writestr("ppt/changesInfos/changesInfo1.xml", '<c:chgInfo xmlns:c="urn:c"><c:chgData name="GEHEIM" userId="GEHEIM"/></c:chgInfo>')

ODF = 'xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/"'
with zipfile.ZipFile("text.odt", "w") as new:
    new.writestr("mimetype", "application/vnd.oasis.opendocument.text")
    new.writestr("content.xml", f'<office:document-content {ODF}><office:annotation><dc:creator>GEHEIM</dc:creator>Gut</office:annotation></office:document-content>', zipfile.ZIP_DEFLATED)
    new.writestr("meta.xml", f'<office:document-meta {ODF}><office:meta><dc:creator>GEHEIM</dc:creator><dc:title>GEHEIM</dc:title></office:meta></office:document-meta>')
with zipfile.ZipFile("figur.ggb", "w") as new:
    new.writestr("geogebra.xml", '<geogebra><construction title="Kreis" author="GEHEIM"><element type="point" label="A"/></construction></geogebra>')

for path in ("blatt.docx", "tabelle.xlsx", "folien.pptx", "text.odt", "figur.ggb"):
    ending = path.rsplit(".", 1)[-1]
    before = open(path, "rb").read()
    nameless.copy(path, f"fertig.{ending}")
    print(ending, "before", len(places(path)) > 0, "after", places(f"fertig.{ending}"), "same", before == open(path, "rb").read())

sheet = Document("fertig.docx")
print("text", sheet.paragraphs[0].text, "comment", [(one.author, one.text) for one in sheet.comments])
with zipfile.ZipFile("fertig.docx") as done, zipfile.ZipFile("blatt.docx") as old:
    print("names", done.namelist() == old.namelist(), "styles", done.read("word/styles.xml") == old.read("word/styles.xml"))
    print("link", b"https://example.org/home/Seite/" in done.read("word/_rels/document.xml.rels"), b'"Normal.dotm"' in done.read("word/_rels/document.xml.rels"))
    print("field", b'INCLUDEPICTURE "bild.png"' in done.read("word/document.xml"))
    media = next(name for name in done.namelist() if name.endswith(".jpg"))
    picture = Image.open(io.BytesIO(done.read(media)))
    print("picture", picture.size, dict(picture.getexif()), list(picture.getdata())[:1] == list(Image.open("foto.jpg").getdata())[:1])
print("slide", Presentation("fertig.pptx").slides[0].shapes.title.text)
cell = load_workbook("fertig.xlsx").active["A1"]
print("cell", cell.value, cell.comment.text, cell.comment.author)
with zipfile.ZipFile("fertig.odt") as done:
    first = done.infolist()[0]
    print("odt", first.filename, first.compress_type, b"Gut" in done.read("content.xml"))
with zipfile.ZipFile("fertig.ggb") as done:
    print("ggb", b'title="Kreis"' in done.read("geogebra.xml"), b'label="A"' in done.read("geogebra.xml"))
`);
  for (const kind of ["docx", "xlsx", "pptx", "odt", "ggb"]) {
    expect(output, `${kind} before True after [] same True`);
  }
  expect(
    output,
    "text Aufgabe 1",
    "comment [('Autor', 'Notiz')]",
    "names True styles True",
    "link True True",
    "field True",
    "picture (40, 20) {274: 6} True",
    "slide Der Globus",
    "cell Tabelle Gut Autor",
    "odt mimetype 0 True",
    "ggb True True",
  );
});

Deno.test("takes the names out of a PDF, and its pages, links and forms stay", async () => {
  const { output } = await succeed(`${READ}
from pypdf import PdfWriter
from pypdf.generic import ArrayObject, DictionaryObject, FloatObject, NameObject, StreamObject, TextStringObject

def box():
    return ArrayObject([FloatObject(number) for number in (0, 0, 9, 9)])
def text(value):
    return TextStringObject(value)
new = PdfWriter()
page = new.add_blank_page(200, 100)
new.add_blank_page(200, 100)
new.add_metadata({"/Author": "GEHEIM", "/Title": "GEHEIM"})
notes = StreamObject()
notes.set_data(b"<x>GEHEIM</x>")
new.root_object[NameObject("/Metadata")] = new._add_object(notes)
page[NameObject("/PieceInfo")] = DictionaryObject({NameObject("/X"): text("GEHEIM")})
remark = DictionaryObject({NameObject("/Subtype"): NameObject("/Text"), NameObject("/Rect"): box(), NameObject("/T"): text("GEHEIM"), NameObject("/Contents"): text("Gut")})
field = DictionaryObject({NameObject("/Subtype"): NameObject("/Widget"), NameObject("/Rect"): box(), NameObject("/T"): text("Feld")})
# One stands directly on the page and one is an object of its own.
page[NameObject("/Annots")] = ArrayObject([remark, new._add_object(DictionaryObject(remark)), new._add_object(field)])
new.add_outline_item("Kapitel", 1)
new.write("datei.pdf")

def inside(path):
    reader = PdfReader(path)
    found = []
    for number in range(1, reader.trailer["/Size"]):
        try:
            thing = reader.get_object(number)
        except Exception:
            continue
        found.append(repr(thing) + (repr(thing.get_data()) if isinstance(thing, StreamObject) else ""))
    return " ".join(found) + repr(reader.trailer)
nameless.copy("datei.pdf", "fertig.pdf")
print("before", "GEHEIM" in inside("datei.pdf"), "after", "GEHEIM" in inside("fertig.pdf") or b"GEHEIM" in open("fertig.pdf", "rb").read())
done = PdfReader("fertig.pdf")
print("pages", len(done.pages), "outline", done.outline[0].title, "about", dict(done.metadata or {}))
print("notes", [(str(one.get_object()["/T"]), str(one.get_object().get("/Contents"))) for one in done.pages[0]["/Annots"]])

new.encrypt(user_password="", owner_password="x")
new.write("zu.pdf")
for path in ("zu.pdf", "alt.doc"):
    try:
        nameless.copy(path, "nichts")
    except Exception as error:
        print(path, type(error).__name__, error)
print("nothing", not os.path.exists("nichts"))
`);
  expect(
    output,
    "before True after False",
    "pages 2 outline Kapitel",
    "notes [('Autor', 'Gut'), ('Autor', 'Gut'), ('Feld', 'None')]",
    "zu.pdf PermissionError locked",
    "alt.doc ValueError",
    "nothing True",
  );
  check(!output.includes("/Author"), output);
});
