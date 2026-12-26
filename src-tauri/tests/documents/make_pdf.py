"""Makes PDFs with text for the tests, here and in workspace/curriculum.test.mjs. It runs in the closed workspace."""
from pypdf import PdfWriter
from pypdf.generic import DecodedStreamObject, DictionaryObject, NameObject


def names(**entries):
    return DictionaryObject({NameObject(f"/{key}"): NameObject(f"/{value}") for key, value in entries.items()})


def make(path, pages, bookmarks=(), **locked):
    """One page for each text. `bookmarks` have a title, a page and whether they belong below the one before."""
    writer = PdfWriter()
    font = names(Type="Font", Subtype="Type1", BaseFont="Helvetica", Encoding="WinAnsiEncoding")
    fonts = DictionaryObject({NameObject("/F"): writer._add_object(font)})
    for text in pages:
        page = writer.add_blank_page(595, 842)
        lines = "".join(f"({line}) Tj T*\n" for line in text.split("\n"))
        content = DecodedStreamObject()
        content.set_data(f"BT /F 11 Tf 14 TL 50 790 Td\n{lines}ET".encode("cp1252"))
        page[NameObject("/Contents")] = writer._add_object(content)
        page[NameObject("/Resources")] = DictionaryObject({NameObject("/Font"): fonts})
    above = None
    for title, page, is_below in bookmarks:
        entry = writer.add_outline_item(title=title, page_number=page - 1, parent=above if is_below else None)
        above = above if is_below else entry
    if locked:
        writer.encrypt(**locked)
    writer.write(path)
