"""A new document in the look of a template of the teacher. Mostly the template is just a finished worksheet or presentation.

    import template
    look = template.load("Angehängt/Vorlagen/Arbeitsblatt.docx")
    look.show()                              # its parts with their numbers
    sheet = look.start(keep=[0])             # its page, header, footer and styles, and of its parts only these
    look.add(sheet, 3, "Miss die Länge.")    # a new part that looks like part 3
    look.save(sheet, "8b/Blatt.docx")        # says which old texts and pictures are still in it

Nobody but the reader can tell what belongs to the look and what is old content. So nothing old comes along unless it is kept
on purpose, and `save` names everything old that is left.
"""
import copy
import datetime
import hashlib
import os

from lxml import etree

import language
import office
import read_text

# With the braces that lxml wants around them.
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
A = "{http://schemas.openxmlformats.org/drawingml/2006/main}"
P = "{http://schemas.openxmlformats.org/presentationml/2006/main}"
R = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}"
P14 = "{http://schemas.microsoft.com/office/powerpoint/2010/main}"

# Parts that belong to a document without being named in its text.
UNNAMED = ("styles", "stylesWithEffects", "numbering", "settings", "webSettings", "fontTable", "theme", "themeOverride", "footnotes",
           "endnotes", "slideLayout", "slideMaster", "notesSlide", "notesMaster", "handoutMaster", "presProps", "viewProps",
           "tableStyles", "chartStyle", "chartColorStyle", "diagramDrawing", "vmlDrawing")
# Settings that would lock the new document, record every change in it or lead back to the old one.
OLD_SETTINGS = ("attachedTemplate", "documentProtection", "writeProtection", "trackRevisions", "mailMerge", "docVars", "rsids")
# What leads from the text to something that does not come along.
LOOSE = ("commentRangeStart", "commentRangeEnd", "commentReference", "footnoteReference", "endnoteReference", "dataBinding")
SHOWN = 80


def load(path):
    if path.lower().endswith(".docx"):
        return Word(path)
    if path.lower().endswith(".pptx"):
        return Slides(path)
    raise ValueError("only .docx and .pptx can be a model for the look")


def prepare(path, to):
    """For the app: a template as an ordinary document. Fails if the agent could not use it."""
    office.as_document(path, to)
    load(to).show()


def write(target, *lines):
    """Replaces the text of a cell, a shape or a paragraph and keeps its format. In a cell or a shape each line becomes a paragraph
    that looks like the old one in its place; a paragraph takes one line. A line of several pieces, for example ("Aufgabe 1:", " Miss …"), keeps the format of each."""
    if hasattr(target, "text_frame"):
        target = target.text_frame
    element = target._element
    if element.tag in (W + "p", A + "p"):
        if _has_picture(element):
            raise ValueError("this paragraph has a picture, which would be gone: use replace")
        if len(lines) != 1:
            raise ValueError("a paragraph takes exactly one line, and its pieces as one tuple")
        new = _like(element, lines[0])
        for child in list(element):
            element.remove(child)
        element.extend(list(new))
        return
    old = [p for p in element if p.tag in (W + "p", A + "p") and not _has_picture(p)]
    if not old:
        raise ValueError("there is no text whose format could be kept")
    for number, line in enumerate(lines or [""]):
        old[-1].addprevious(_like(old[min(number, len(old) - 1)], line))
    for p in old:
        element.remove(p)


def replace(document, old, new):
    """Replaces a text everywhere, also in headers, text boxes and groups. Returns how often."""
    if hasattr(document, "slides"):
        from pptx_edit import replace_text
        return replace_text(document, old, new)
    from docx_common import iter_all_paragraphs, replace_in_paragraph
    return sum(replace_in_paragraph(paragraph, old, new) for paragraph in iter_all_paragraphs(document))


class _Look:
    def __init__(self, path):
        self.path = path

    def save(self, document, path):
        """Saves without what the pages do not show, and says what they still have in common with the template."""
        for part in document.part.package.iter_parts():
            if hasattr(part, "_element"):
                _forget_unused(part)
        folder = os.path.dirname(path)
        os.makedirs(folder or ".", exist_ok=True)
        document.save(path)
        old, new = self._open(self.path), self._open(path)
        texts = {text for _, text in self._texts(old)}
        left = [f"- {place}: {text}" for place, text in self._texts(new) if text in texts]
        pictures = set(_pictures(old))
        same = [picture for picture in _pictures(new) if picture in pictures]
        print(f"Saved {path}.")
        if left or same:
            print("This is the same as in the template. Keep what belongs to the look and replace old content:")
            print(*dict.fromkeys(left), sep="\n")
            print(f"- pictures: {len(same)}")

    def _part(self, parts, number):
        if not 0 <= number < len(parts):
            raise ValueError(f"the template has no part {number}, only 0 to {len(parts) - 1}")
        return parts[number]


class Word(_Look):
    def __init__(self, path):
        super().__init__(path)
        self.parts = _parts(self._open(path))

    def _open(self, path):
        from docx import Document
        from docx_common import iter_part_roots
        from docx_revisions import resolve
        document = Document(path)
        resolve(document, accept=True)
        for root in iter_part_roots(document):
            for element in list(root.iter(*(W + name for name in LOOSE))):
                element.getparent().remove(element)
        language.follow_text(document)
        return document

    def show(self):
        document = self._open(self.path)
        for title, parts in read_text.headers_and_footers(document):
            # A section without its own has that of the section before.
            lines = [_short(line) for part in parts for line in read_text.lines_of(part._element)]
            for line in dict.fromkeys(filter(None, lines)):
                print(f"{title}: {line}")
        names = {style.style_id: style.name for style in document.styles}
        for number, part in enumerate(self.parts):
            kind = etree.QName(part).localname
            if kind != "p":
                text = " ".join(read_text.lines_of(part))
                print(f"{number} {'table' if kind == 'tbl' else 'fixed part'}: {_short(text)}")
                continue
            style = part.find(f"{W}pPr/{W}pStyle")
            look = names.get(style.get(W + "val"), "") if style is not None else "Normal"
            numbered = ", numbered" if part.find(f"{W}pPr/{W}numPr") is not None else ""
            pieces = " + ".join(f'"{_short(text)}"' for _, text in _pieces(part))
            boxes = "".join(f" [text box: {_short(line)}]" for line in read_text.boxes_of(part))
            picture = " [picture]" if _has_picture(part) else ""
            print(f"{number} {look}{numbered}: {pieces}{boxes}{picture}")

    def start(self, keep=()):
        document = self._open(self.path)
        body = document.element.body
        parts = _parts(document)
        kept = [self._part(parts, number) for number in keep]
        # Headers and footers of a later section can come from the first one, and the first page has the look.
        page = copy.deepcopy(next(body.iter(W + "sectPr"), None))
        for child in list(body):
            if child not in kept:
                body.remove(child)
        for section in list(body.iter(W + "sectPr")):
            section.getparent().remove(section)
        if page is not None:
            for change in page.findall(W + "sectPrChange"):
                page.remove(change)
            body.append(page)
        settings = document.settings.element
        for element in list(settings.iter(*(W + name for name in OLD_SETTINGS))):
            element.getparent().remove(element)
        for rel in document.part.rels.values():
            if rel.reltype.endswith(("/footnotes", "/endnotes")):
                _forget_notes(rel.target_part)
        _forget_origin(document)
        return document

    def add(self, document, number, *pieces):
        """Adds a part that looks like this one of the template: a paragraph with this text, or an empty table, whose cells
        `write` fills. Several pieces keep the formats that `show` puts a plus between."""
        from docx.table import Table
        from docx.text.paragraph import Paragraph
        old = self._part(self.parts, number)
        if old.tag == W + "p":
            new = _like(old, pieces)
        elif old.tag == W + "tbl":
            new = copy.deepcopy(old)
            for p in list(new.iter(W + "p")):
                if p.getparent() is not None:
                    p.getparent().replace(p, _like(p, ""))
        else:
            raise ValueError(f"part {number} can only be kept")
        body = document.element.body
        if body.sectPr is None:
            body.append(new)
        else:
            body.sectPr.addprevious(new)
        return (Paragraph if new.tag == W + "p" else Table)(new, document._body)

    def _texts(self, document):
        yield from _texts("text", document.element.body, W)
        for title, parts in read_text.headers_and_footers(document):
            for part in parts:
                yield from _texts(title, part._element, W)


class Slides(_Look):
    def _open(self, path):
        from pptx import Presentation
        deck = Presentation(path)
        language.follow_text(deck)
        return deck

    def save(self, document, path):
        language.fill_slides(document)
        super().save(document, path)

    def show(self):
        deck = self._open(self.path)
        for number, layout in enumerate(deck.slide_layouts):
            print(f"layout {number}: {layout.name}")
        for number, slide in enumerate(deck.slides):
            print(f"slide {number}, layout \"{slide.slide_layout.name}\":")
            for place, shape in enumerate(slide.shapes):
                kind = "placeholder" if shape.is_placeholder else etree.QName(shape._element).localname
                text = " / ".join(read_text.lines_of(shape._element))
                print(f"  shape {place}, {kind} \"{shape.name}\": {_short(text)}")

    def start(self, keep=()):
        from pptx_edit import duplicate_slide, has_chart, remove_slide
        deck = self._open(self.path)
        slides = list(deck.slides)
        for number in keep:
            slide = self._part(slides, number)
            if keep.count(number) > 1 and has_chart(slide):
                raise ValueError(f"slide {number} has a chart and can only be kept once")
        for slide in slides:
            for rel_id, rel in list(slide.part.rels.items()):
                if rel.reltype.endswith("/notesSlide"):
                    slide.part.rels.pop(rel_id)
            slide._element.attrib.pop("show", None)
            for timing in slide._element.findall(P + "timing"):
                slide._element.remove(timing)
        entries = deck.slides._sldIdLst
        ids = list(entries)
        order = []
        for number in keep:
            if ids[number] in order:
                duplicate_slide(deck, number)
                order.append(entries[-1])
            else:
                order.append(ids[number])
        for entry in [entry for entry in ids if entry not in order]:
            remove_slide(deck, list(entries).index(entry))
        entries.extend(order)
        # Sections and shows of their own name slides that are gone, and a lock is not wanted in the new file.
        for element in list(deck.element):
            if element.tag in (P + "custShowLst", P + "modifyVerifier"):
                deck.element.remove(element)
        for section in list(deck.element.iter(P14 + "sectionLst")):
            extension = section.getparent()
            extension.getparent().remove(extension)
        _forget_origin(deck)
        return deck

    def _texts(self, deck):
        from pptx_edit import has_chart
        for number, slide in enumerate(deck.slides):
            yield from _texts(f"slide {number}", slide._element, A)
            if has_chart(slide):
                yield f"slide {number}", read_text.CHART
        for master in deck.slide_masters:
            for part in (master, *master.slide_layouts):
                place = "master" if part is master else f"layout \"{part.name}\""
                for shape in part.shapes:
                    # The others only show where the text of a slide goes.
                    if not shape.is_placeholder:
                        yield from _texts(place, shape._element, A)


def _parts(document):
    return [child for child in document.element.body if child.tag in (W + "p", W + "tbl", W + "sdt")]


def _texts(place, root, space):
    for p in root.iter(space + "p"):
        text = " ".join(read_text.text_of(p).replace(read_text.PICTURE, "").split())
        if any(sign.isalnum() for sign in text):
            yield place, text


def _short(text):
    text = " ".join(text.split())
    return text if len(text) <= SHOWN else f"{text[:SHOWN]}…"


def _has_picture(element):
    return any(etree.QName(one).localname in ("drawing", "pict", "object") for one in element.iter(etree.Element))


def _pieces(p):
    """The texts of a paragraph with the format of each, without the text boxes in it."""
    space = p.tag[:-1]
    pieces = []
    for run in p.iter(space + "r", space + "fld"):
        if next(run.iterancestors(space + "p")) is not p:
            continue
        text = read_text.text_of(run).replace(read_text.PICTURE, "")
        format = run.find(space + "rPr")
        key = b"" if format is None else etree.tostring(format, method="c14n")
        if not text:
            continue
        if pieces and pieces[-1][0] == key:
            pieces[-1] = (key, format, pieces[-1][2] + text)
        else:
            pieces.append((key, format, text))
    return [(format, text) for _, format, text in pieces]


def _like(p, pieces):
    """A new paragraph that looks like this one and has this text."""
    space = p.tag[:-1]
    new = p.makeelement(p.tag)
    settings = p.find(space + "pPr")
    if settings is not None:
        settings = copy.deepcopy(settings)
        for element in list(settings.iter(W + "sectPr", W + "pPrChange")):
            element.getparent().remove(element)
        new.append(settings)
    # An empty paragraph has the format for its text at its end.
    end = W + "rPr" if space == W else A + "endParaRPr"
    formats = [format for format, _ in _pieces(p)]
    if not formats:
        formats = [p.find(f"{W}pPr/{end}" if space == W else end)]
    pieces = [pieces] if isinstance(pieces, str) else pieces
    if not any(pieces) and formats[0] is not None:
        # So that a text that is written into it later looks like the old one.
        holder = new
        if space == W:
            holder = settings if settings is not None else etree.SubElement(new, W + "pPr")
            for known in holder.findall(end):
                holder.remove(known)
        holder.append(_format(end, formats[0]))
        return new
    for number, piece in enumerate(pieces):
        format = formats[min(number, len(formats) - 1)]
        for part, line in enumerate(piece.split("\n")):
            if part:
                new.append(_run(space, format, None))
            if line:
                new.append(_run(space, format, line))
    return new


def _format(name, format):
    """A copy of this format under another name, without the note of what it was before."""
    own = etree.Element(name, dict(format.attrib))
    own.extend(copy.deepcopy(child) for child in format)
    for element in list(own.iter(W + "rPrChange", W + "ins", W + "del")):
        element.getparent().remove(element)
    return own


def _run(space, format, text):
    """A run with this text, or a new line."""
    is_break = text is None
    run = etree.Element(space + ("br" if is_break and space == A else "r"))
    if format is not None:
        run.append(_format(space + "rPr", format))
    if is_break and space == W:
        etree.SubElement(run, W + "br")
    if text:
        for number, piece in enumerate(text.split("\t") if space == W else [text]):
            if number:
                etree.SubElement(run, W + "tab")
            element = etree.SubElement(run, space + "t")
            element.text = piece
            if space == W:
                element.set("{http://www.w3.org/XML/1998/namespace}space", "preserve")
    return run


def _forget_unused(part):
    """Pictures and other parts that no page shows any more would still lie in the file."""
    root = part._element
    named = {value for element in root.iter() for name, value in element.attrib.items() if name.startswith(R)}
    for rel_id, rel in list(part.rels.items()):
        if rel_id not in named and rel.reltype.rsplit("/", 1)[-1] not in UNNAMED:
            part.rels.pop(rel_id)


def _forget_notes(part):
    """Leaves only the lines above the notes, which have a type."""
    root = etree.fromstring(part.blob)
    for note in [note for note in root if note.get(W + "type") is None]:
        root.remove(note)
    part._blob = etree.tostring(root, xml_declaration=True, encoding="UTF-8", standalone=True)


def _forget_origin(document):
    """The title, the author and the small picture of the first page belong to the old document."""
    package = document.part.package
    # python-pptx calls them `_rels` and python-docx `rels`.
    rels = package._rels if hasattr(package, "_rels") else package.rels
    for rel_id, rel in list(rels.items()):
        if not rel.reltype.endswith(("/officeDocument", "/core-properties")):
            rels.pop(rel_id)
    about = document.core_properties
    for name in ("author", "category", "comments", "content_status", "identifier", "keywords", "last_modified_by", "subject",
                 "title", "version"):
        setattr(about, name, "")
    about.revision = 1
    about.created = about.modified = datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None)


def _pictures(document):
    for part in document.part.package.iter_parts():
        if str(part.content_type).startswith("image/"):
            yield hashlib.sha256(part.blob).digest()
