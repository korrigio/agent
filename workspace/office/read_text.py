"""The text of a document in reading order, for the agent.

    import read_text
    print(read_text.text("Globus/Plan.docx"))

"[picture]" stands where a picture is. What a picture shows can only be seen by looking at the page.
"""
import json
import os
import re
import time
import zipfile

from lxml import etree

W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
M = "http://schemas.openxmlformats.org/officeDocument/2006/math"
# The two parts of these pieces of a formula, and what stands between them.
FORMULAS = {"f": ("num", ")/(", "den"), "sSup": ("e", ")^(", "sup"), "sSub": ("e", ")_(", "sub")}
PICTURE = "[picture]"
CHART = "[chart]"
PLAIN = ("txt", "md", "csv", "tsv", "html", "htm", "xml", "json", "svg", "tex", "rtf")
# Less text on a page of a PDF is a page number or a heading above a scan.
LITTLE = 20
# Letters that a font joins, a hyphen that is only for the end of a line, and a space at which no line ends.
SIGNS = str.maketrans({
    "ﬀ": "ff", "ﬁ": "fi", "ﬂ": "fl", "ﬃ": "ffi", "ﬄ": "ffl", "ﬅ": "st", "ﬆ": "st", "\u00ad": "", "\u00a0": " ",
})
# In a PDF these are signs of a font of its own, mostly bullets.
PRIVATE = re.compile("[\ue000-\uf8ff]")
CONTROL = re.compile("[\x00-\x08\x0b-\x1f\x7f\ud800-\udfff]")
# What this module writes itself where there is no text, and signs that are no text either.
NO_TEXT = re.compile(r"^--- .* ---$|\[picture\]|\[chart\]|[\W_]", re.MULTILINE)


def _name(element):
    return etree.QName(element).localname if isinstance(element.tag, str) else ""


def text_of(element):
    """The text of one paragraph, without the text boxes in it."""
    name = _name(element)
    if name in ("Fallback", "txbxContent", "delText", "instrText", "pPr"):
        return ""
    if name == "t":
        return element.text or ""
    if name == "tab":
        return "\t"
    if name in ("br", "cr"):
        return "\n"
    if name in ("pic", "imagedata"):
        return PICTURE
    if name == "chart":
        return CHART
    if name in FORMULAS and element.tag == f"{{{M}}}{name}":
        first, between, second = FORMULAS[name]
        parts = {_name(part): text_of(part) for part in element}
        return f"({parts.get(first, '')}{between}{parts.get(second, '')})"
    return "".join(map(text_of, element))


def boxes_of(element):
    for child in element:
        if _name(child) == "txbxContent":
            yield from lines_of(child)
        elif _name(child) != "Fallback":
            yield from boxes_of(child)


def lines_of(element, headings=None):
    name = _name(element)
    if name == "Fallback":
        return
    if name == "tr":
        cells = [" / ".join(filter(None, lines_of(cell))) for cell in element if _name(cell) == "tc"]
        yield f"| {' | '.join(cells)} |"
    elif name == "p" and element.tag in (f"{{{W}}}p", f"{{{A}}}p"):
        style = element.find(f"{{{W}}}pPr/{{{W}}}pStyle")
        level = (headings or {}).get(style.get(f"{{{W}}}val"), 0) if style is not None else 0
        text = text_of(element)
        yield f"{'#' * level} {text}" if level and text else text
        yield from boxes_of(element)
    elif name in ("pic", "imagedata"):
        yield PICTURE
    elif name == "chart":
        yield CHART
    else:
        for child in element:
            yield from lines_of(child, headings)


def _docx(path):
    from docx import Document
    document = Document(path)
    headings = {}
    for style in document.styles:
        name, _, level = (style.name or "").partition(" ")
        if name == "Heading" and level.isdigit():
            headings[style.style_id] = int(level)
    yield from lines_of(document.element.body, headings)
    for title, parts in headers_and_footers(document):
        seen = []
        for element in (part._element for part in parts):
            # A section without its own has that of the section before.
            if element not in seen:
                seen.append(element)
                if any(lines := list(lines_of(element))):
                    yield from (f"--- {title} ---", *lines)


def headers_and_footers(document):
    """Those that the pages show. The ones for a first page and for even pages can be stored without being shown."""
    has_even = document.settings.odd_and_even_pages_header_footer
    headers, footers = [], []
    for section in document.sections:
        headers.append(section.header)
        footers.append(section.footer)
        if section.different_first_page_header_footer:
            headers.append(section.first_page_header)
            footers.append(section.first_page_footer)
        if has_even:
            headers.append(section.even_page_header)
            footers.append(section.even_page_footer)
    return ("header", headers), ("footer", footers)


def _slides(path):
    """Whether each slide is hidden, and its lines with the notes."""
    from office import open_presentation
    for slide in open_presentation(path).slides:
        lines = list(lines_of(slide._element))
        if slide.has_notes_slide and (notes := slide.notes_slide.notes_text_frame):
            if notes.text.strip():
                lines.append(f"Notes: {notes.text}")
        yield slide._element.get("show") == "0", lines


def _pptx(path):
    for number, (is_hidden, lines) in enumerate(_slides(path), 1):
        yield f"--- slide {number}{' (hidden)' if is_hidden else ''} ---"
        yield from lines


def clean(text):
    """The text of a page without signs that only its font understands."""
    text = CONTROL.sub("", PRIVATE.sub("•", text.translate(SIGNS)))
    return "\n".join(line.rstrip() for line in text.split("\n")).strip()


def pages_of(reader):
    """The text of every page of a PDF. One that cannot be read is empty, because it can still be looked at."""
    pages, problems = [], []
    for number, page in enumerate(reader.pages, 1):
        try:
            pages.append(clean(page.extract_text()))
        except MemoryError:
            # It says nothing about the page.
            raise
        except Exception as error:
            problems.append(error)
            print(f"page {number} cannot be read: {type(error).__name__}: {error}")
            pages.append("")
    if problems and len(problems) == len(pages):
        raise problems[0]
    return pages


def _pdf(path):
    from pypdf import PdfReader
    for number, text in enumerate(pages_of(PdfReader(path)), 1):
        yield f"--- page {number} ---"
        yield text
        if len(text) < LITTLE:
            yield "(hardly any text: look at this page)"


def _odt(path):
    with zipfile.ZipFile(path) as package:
        root = etree.fromstring(package.read("content.xml"), etree.XMLParser(resolve_entities=False))
    for element in root.iter():
        if _name(element) in ("h", "p"):
            yield "".join(element.itertext())
        elif _name(element) == "image":
            yield PICTURE


def _xlsx(path):
    from openpyxl import load_workbook
    for sheet in load_workbook(path, read_only=True, data_only=True):
        yield f"--- sheet {sheet.title} ---"
        for row in sheet.iter_rows(values_only=True):
            if any(cell is not None for cell in row):
                yield f"| {' | '.join('' if cell is None else str(cell) for cell in row)} |"


def _plain(path):
    with open(path, "rb") as file:
        content = file.read()
    try:
        yield content.decode("utf-8-sig")
    except UnicodeDecodeError:
        yield content.decode("cp1252", errors="replace")


READERS = {
    "docx": _docx,
    "pptx": _pptx,
    "ppsx": _pptx,
    "pdf": _pdf,
    "odt": _odt,
    "xlsx": _xlsx,
    **dict.fromkeys(PLAIN, _plain),
}


def _ending(path):
    return os.path.splitext(path)[1].lower().removeprefix(".")


def text(path):
    """The whole text, or None for a kind of file without readable text."""
    reader = READERS.get(_ending(path))
    return None if reader is None else "\n".join(reader(path)).strip()


def report(paths, limit):
    """Prints for the app what it hands on to the agent: text, length of the whole text and problem of each file."""
    files = []
    for path in paths:
        try:
            whole = text(path)
            problem = None if whole is not None else "this kind of file has no readable text"
        except MemoryError:
            raise
        except Exception as error:
            whole, problem = None, f"the text cannot be read: {type(error).__name__}: {error}"
        whole = whole or ""
        files.append({"text": whole[:limit], "length": len(whole), "problem": problem})
    print(json.dumps(files, ensure_ascii=False))


def _parts(path):
    """What the numbers of the parts count, and the text of each one. Without a unit nobody knows where a page ends."""
    ending = _ending(path)
    if ending == "pdf":
        from pypdf import PdfReader
        return "page", pages_of(PdfReader(path))
    if ending in ("pptx", "ppsx"):
        return "slide", [clean("\n".join(lines)) for _, lines in _slides(path)]
    return None, [clean(text(path) or "")]


def _for_search(path, limit):
    try:
        unit, parts = _parts(path)
    except MemoryError:
        raise
    except Exception as error:
        print(f"a file cannot be read: {type(error).__name__}: {error}")
        return {"unit": None, "parts": [], "without_text": 0, "is_cut": False, "is_unreadable": True}
    little = LITTLE if unit == "page" else 1
    without_text = sum(len(NO_TEXT.sub("", part)) < little for part in parts)
    kept, room = [], limit
    for part in parts:
        kept.append(part[:max(room, 0)])
        room -= len(part)
    return {"unit": unit, "parts": kept, "without_text": without_text, "is_cut": room < 0, "is_unreadable": False}


def report_for_search(paths, limit, seconds):
    """Prints for the app the texts of the first files, as many as it reads in this time, but at least one. Removes all files, so
    that they do not go back to the app."""
    begun = time.monotonic()
    files = []
    try:
        for path in paths:
            if files and time.monotonic() - begun > seconds:
                break
            files.append(_for_search(path, limit))
            os.remove(path)
    finally:
        for path in filter(os.path.exists, paths):
            os.remove(path)
    print(json.dumps(files, ensure_ascii=False))
