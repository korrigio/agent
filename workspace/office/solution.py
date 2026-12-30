"""The solution of a worksheet: the finished sheet, filled in where the pupils write.

    import solution
    solution.add_lines(sheet, 3)                                 # while the sheet is made: lines for an answer

    filled = solution.load("8b/Blatt.docx")
    filled.lines("1. Nenne einen Grund.", "Die Erde dreht sich.")           # on the lines after this task
    filled.gaps("2. Kairo liegt bei ____ und ____.", "30° Nord", "31° Ost")  # one answer for each gap
    filled.save("8b/Blatt Lösung.docx")                          # says what is still empty

A task is named by its whole text, as `read_text` prints it. So a program with old answers is refused when a task has changed.
An answer consists of texts and formulas; a formula is a tuple of the parts that `add_formula` takes. Nothing on the sheet moves:
an answer that does not fit into its room is refused, because then it is too long or the room is too small.
"""
import copy
import hashlib
import importlib.util
import math
import os
import re
import unicodedata

from docx import Document
from docx.oxml import OxmlElement, parse_xml
from docx.oxml.ns import nsdecls, qn
from docx.shared import Emu, Mm, Pt, RGBColor, Twips
from docx.table import Table
from docx.text.paragraph import Paragraph
from docx.text.run import Run
from lxml import etree

import read_text
from formula import add_formula

W, A, M = (f"{{{space}}}" for space in (read_text.W, read_text.A, read_text.M))
EMBED = qn("r:embed")
# Dark enough for a grey print, where the answers are still in italics.
COLOUR = RGBColor(0xC0, 0, 0)
LINE_COLOUR = "7F7F7F"
# The description of a table with lines, which stays when the teacher saves the sheet in Word.
LINES = "Linien für die Antwort"
GAP = re.compile(r"_{3,}|\.{5,}|…{2,}")
# What can stand before a gap that is only room for the answer. With any other words the gap can belong to a task of its own.
LABEL = re.compile(r"(Antwort(satz)?|Lösung|Ergebnis|Rechnung|Begründung|Erklärung|Answer|Réponse)\s*:?", re.IGNORECASE)
# The converter takes "☒" from another font than "☐", which makes the line higher.
BOXES, TICKED = "☐□", "☑"
# Answers are measured in Helvetica. Of the usual fonts only these are wider.
WIDE_FONTS = ("verdana", "dejavu sans", "courier new", "lucida console")
WIDER = 1.2
# In sizes of the font: the width of an underscore, of a sign that Helvetica does not have and of the sign of a root, and the height of a line of
# text and of one with a fraction.
UNDERSCORE, UNKNOWN, ROOT, LINE, FRACTION = 0.5, 0.7, 0.8, 1.25, 2.6
# In a cell of Word, on each side.
CELL_MARGIN = Mm(1.9)
# Between two columns, when the document does not say it.
COLUMN_SPACE = Twips(720)
# The numbers of the boxes with the title, far from those that a sheet has already.
FIRST_BOX = 9000

_font = None


def add_lines(target, count, height_mm=9):
    """Adds lines for an answer at the end of a document or a cell. Each is a cell of a fixed height, so filling it moves nothing."""
    is_cell = hasattr(target, "_tc")
    width = (_inside(target) if is_cell else _column(target)).twips
    row = f"""<w:tr><w:trPr><w:cantSplit/><w:trHeight w:val="{Mm(height_mm).twips}" w:hRule="exact"/></w:trPr><w:tc><w:tcPr>
        <w:tcW w:w="{width}" w:type="dxa"/>
        <w:tcBorders><w:bottom w:val="single" w:sz="4" w:space="0" w:color="{LINE_COLOUR}"/></w:tcBorders><w:vAlign w:val="bottom"/>
        </w:tcPr>{_paragraph_without_space("240", "auto")}</w:tc></w:tr>"""
    table = parse_xml(f"""<w:tbl {nsdecls("w")}><w:tblPr><w:tblW w:w="{width}" w:type="dxa"/><w:tblInd w:w="0" w:type="dxa"/>
        <w:tblLayout w:type="fixed"/><w:tblCellMar><w:left w:w="0" w:type="dxa"/><w:right w:w="0" w:type="dxa"/></w:tblCellMar>
        <w:tblCaption w:val="{LINES}"/></w:tblPr><w:tblGrid><w:gridCol w:w="{width}"/></w:tblGrid>{row * count}</w:tbl>""")
    # Keeps what follows away from the last line. A cell has to end with a paragraph anyway.
    for element in (table, parse_xml(_paragraph_without_space("120", "exact"))):
        if is_cell:
            target._tc.append(element)
        else:
            target.element.body.sectPr.addprevious(element)
    return Table(table, target if is_cell else target._body)


def load(path, title="Lösung"):
    return Solution(path, title)


class Solution:
    def __init__(self, path, title):
        self.path = path
        self.document = Document(path)
        # The rooms with an answer, and the words that stood there before it.
        self._done = {}
        # What each paragraph says on the sheet, before anything is filled in.
        self._given = [(p, _key(read_text.text_of(p))) for p in self.document.element.body.iter(W + "p")
                       if next(p.iterancestors("{*}Fallback"), None) is None]
        self._mark(title)

    def lines(self, task, *pieces):
        """Writes one answer on the lines directly after this task: those of `add_lines`, or rows of underscores or dots. "\\n" begins a
        new one."""
        _check_visible(pieces)
        room = self._room_after(task)
        if _is_lines(room):
            rows = [p for p in room.iter(W + "p") if not read_text.text_of(p).strip()]
            width = room.tblGrid.gridCol_lst[0].w
            self._check_height(rows[0], pieces, room.tr_lst[0].trHeight_val)
            for p, line in zip(rows, _spread(pieces, [self._room(p, width) for p in rows])):
                p.extend(_runs(line))
            self._done[room] = ""
            return
        rows = [room]
        while (after := rows[-1].getnext()) is not None and GAP.search(_text(after)) and not _words(after):
            rows.append(after)
        self._fill(self._plan([(p, gap) for p in rows for gap in GAP.finditer(_text(p))], pieces))
        # Also those that the answer did not need.
        for p in rows:
            self._done.setdefault(p, "")

    def gaps(self, target, *answers):
        """Writes one answer into each gap of a paragraph or a cell. An answer of several pieces is a list."""
        answers = [answer if isinstance(answer, list) else [answer] for answer in answers]
        for answer in answers:
            _check_visible(answer)
        p = self._find(target)
        if p in self._done:
            raise ValueError(f"„{' '.join(_text(p).split())}“ has an answer already")
        gaps = list(GAP.finditer(_text(p)))
        if len(gaps) != len(answers):
            raise ValueError(f"there are {len(gaps)} gaps and {len(answers)} answers")
        self._fill([place for gap, answer in zip(gaps, answers) for place in self._plan([(p, gap)], answer)])

    def write(self, cell, *pieces):
        """Writes an answer into a cell, below or after what stands there. Its row does not get higher."""
        _check_visible(pieces)
        given = cell._tc.findall(W + "p")
        empty = [p for p in given if not read_text.text_of(p).strip()]
        p = empty[0] if empty else given[-1]
        room = self._room(p, _inside(cell))
        row = next(cell._tc.iterancestors(W + "tr"))
        height = row.trHeight_val
        self._check_height(p, pieces, height)
        rows = int(height.pt / self._size(p) / LINE) if height else 0
        rows = max(rows, *(len(other.findall(W + "p")) for other in row.findall(W + "tc"))) - len(given) + max(len(empty), 1)
        before = f"{_text(p).rstrip()} " if _text(p).strip() else ""
        lines = _spread(pieces, [room - _ems(before), *[room] * (rows - 1)])
        if before and not _text(p).endswith(" "):
            lines[0].insert(0, " ")
        for number, line in enumerate(lines):
            if number:
                p.append(parse_xml(f"<w:r {nsdecls('w')}><w:br/></w:r>"))
            p.extend(_runs(line, _format_of(p)))
        # The answer stands where these were.
        for spare in empty[1:len(lines)]:
            cell._tc.remove(spare)

    def table(self, text):
        """The table in which a paragraph with this whole text stands."""
        table = next(self._find(text).iterancestors(W + "tbl"), None)
        if table is None:
            raise ValueError(f"„{text}“ is not in a table")
        return Table(table, self.document._body)

    def tick(self, target, word=None):
        """Ticks the box in a paragraph or a cell; of several boxes the one of this word."""
        p = self._find(target)
        text = _text(p)
        found = list(re.finditer(f"[{BOXES}]", text))
        if word is not None:
            # "☐ wahr ☐ falsch" or "wahr ☐ falsch ☐"
            behind = text.rstrip().endswith(tuple(BOXES + TICKED))
            word = rf"(?<!\w){re.escape(word)}(?!\w)"
            found = list(re.finditer(rf"(?<={word})\s*[{BOXES}]" if behind else rf"[{BOXES}](?=\s*{word})", text))
        if len(found) != 1:
            raise ValueError(f"{len(found)} boxes could be meant in „{text}“")
        [run] = _cut(p, found[0].end() - 1, found[0].end())
        run.find(W + "t").text = TICKED
        Run(run, None).font.color.rgb = COLOUR

    def picture(self, old, new):
        """Puts a picture in the place of another one. Both are files with the same proportions."""
        from PIL import Image
        with open(old, "rb") as one, open(new, "rb") as other:
            wanted, added = (hashlib.sha256(file.read()).digest() for file in (one, other))
        if wanted == added:
            raise ValueError(f"{old} and {new} are the same picture")
        part = self.document.part
        found = [blip for blip in self.document.element.body.iter(A + "blip") if blip.get(EMBED)
                 and hashlib.sha256(part.related_parts[blip.get(EMBED)].blob).digest() == wanted]
        if len(found) != 1:
            raise ValueError(f"{old} is {len(found)} times on the sheet; `docx_read --images` gives the pictures that are there")
        with Image.open(old) as before, Image.open(new) as after:
            if abs(before.width / before.height - after.width / after.height) > 0.01:
                raise ValueError(f"the pictures have different proportions: {before.size} and {after.size}")
        [blip], before = found, found[0].get(EMBED)
        blip.set(EMBED, part.get_or_add_image(new)[0])
        for other_format in blip.findall(A + "extLst"):
            # Word would go on showing the old picture from there.
            blip.remove(other_format)
        part.drop_rel(before)

    def save(self, path):
        if os.path.abspath(path) == os.path.abspath(self.path):
            raise ValueError("the solution is a file of its own, and this is the sheet of the pupils")
        self.document.save(path)
        print(f"Saved {path}.")
        empty, last = [], ""
        for block in self.document.element.body.iter(W + "p", W + "tbl"):
            text = " ".join(_text(block).split())
            if _is_lines(block) and block not in self._done:
                empty.append(f"- the lines after: {last}")
            elif block not in self._done and GAP.search(text):
                empty.append(f"- {text}")
            last = text or last
        if empty:
            print("Still empty, which is right only for the name, the date and the like:", *dict.fromkeys(empty), sep="\n")

    def _find(self, target):
        """The paragraph with this whole text, the last one when the text goes over several, that of a cell, or this one."""
        if hasattr(target, "_tc"):
            paragraphs = target._tc.findall(W + "p")
            return next((p for p in paragraphs if _text(p).strip()), paragraphs[0])
        if not isinstance(target, str):
            return target._p
        wanted = _key(target)
        given = [(p, text) for p, text in self._given if text]
        # The text of a sheet can be copied with the words in its drawings and without them.
        beside = [(p, text) for p, text in given if next(p.iterancestors(W + "txbxContent"), None) is None]
        found = list(dict.fromkeys([*_ends(given, wanted), *_ends(beside, wanted)]))
        if len(found) == 1:
            return found[0]
        if found:
            raise ValueError(f"„{target}“ stands {len(found)} times on the sheet: take the text before it as well")
        whole = [text for _, text in given if wanted and wanted in text]
        if whole:
            raise ValueError(f"„{target}“ is only a part of „{whole[0]}“: give the whole text, and check that the answer is right for it")
        raise ValueError(f"„{target}“ does not stand on the sheet like this. Read the sheet as it is now: if the task has changed, "
                         "solve it again, and then give its whole text")

    def _room_after(self, task):
        """The lines or the first row directly after this task. With a text or a picture between them they could belong to another one."""
        p = self._find(task)
        if not isinstance(task, str):
            # A cell or a paragraph, which the errors name by what stands there.
            task = _text(p).strip()
        blocks = list(self.document.element.body.iter(W + "p", W + "tbl"))
        blocks = blocks[blocks.index(p) + 1:]
        if p in self._done or GAP.search(_text(p)):
            # A text with a gap can have lines of its own below it: "Kairo liegt bei ____. Begründe."
            after = p.getnext()
            blocks = [after if after is not None and _is_lines(after) else p]
        boxes = list(p.iterancestors(W + "txbxContent"))
        for block in blocks:
            box = next(block.iterancestors(W + "txbxContent"), None)
            if box is not None and box not in boxes and any(map(_words, box.iter(W + "p"))):
                # The words in a drawing, for example, which stand beside the text and not in it.
                continue
            is_answered = block in self._done
            words = self._done[block] if is_answered else _words(block)
            has_room = is_answered or _is_lines(block) or GAP.search(_text(block))
            if has_room and (block is p or not words or LABEL.fullmatch(words)):
                if is_answered:
                    raise ValueError(f"the lines after „{task}“ have an answer already")
                if _is_diagonal(p, block):
                    raise ValueError(f"the next lines after „{task}“ are in another row and column of the table: "
                                     "give the cell with the lines instead of words")
                return block
            if words:
                raise ValueError(f"between „{task}“ and the next lines stands „{words}“, which can be a task of its own. If it belongs to "
                                 "this one, give the text of both. If this task has no lines, make them on the sheet")
        raise ValueError(f"after „{task}“ there are no lines")

    def _plan(self, places, pieces):
        """What of one answer goes into which of these gaps. Refuses it before anything is written."""
        if any(_has_fraction(piece) for piece in pieces):
            raise ValueError("a fraction is higher than this line: write it with a slash, or give the sheet lines with `add_lines`")
        return list(zip(places, _spread(pieces, [_ems(gap[0]) for _, gap in places])))

    def _fill(self, plan):
        for (p, _), _ in plan:
            self._done.setdefault(p, _words(p))
        # From the end, so that the places of the others stay right.
        for (p, gap), line in reversed(plan):
            runs = _cut(p, *gap.span())
            sign = gap[0][0]
            answer = _runs(line, runs[0].find(W + "rPr"), "single" if sign == "_" else "dotted")
            if _ems(gap[0]) < self._room(p, _column(self.document)):
                # As the gap before, the answer stays on one line.
                for text in (text for run in answer for text in run.iter(W + "t")):
                    text.text = text.text.replace(" ", "\u00a0")
            for run in answer:
                runs[0].addprevious(run)
            # What is left of the gap stays, so that the text after it keeps its place.
            runs[0].find(W + "t").text = sign * int((_ems(gap[0]) - sum(map(_ems, line))) / _ems(sign))
            for run in runs[1:]:
                run.getparent().remove(run)

    def _room(self, p, width):
        """This width in sizes of the font of a paragraph, as `_ems` measures."""
        fonts = [run.font.name for run in Paragraph(p, self.document._body).runs] + [style.font.name for style in self._styles(p)]
        font = next(filter(None, fonts), "")
        return width.pt / self._size(p) / (WIDER if font.lower() in WIDE_FONTS else 1)

    def _size(self, p):
        """The size of the font of a paragraph in points."""
        sizes = [run.font.size for run in Paragraph(p, self.document._body).runs] + [style.font.size for style in self._styles(p)]
        default = self.document.styles.element.find(f"{W}docDefaults/{W}rPrDefault/{W}rPr/{W}sz")
        # Word takes 10 points when nothing says otherwise.
        sizes.append(Pt(10) if default is None else Pt(int(default.get(W + "val")) / 2))
        return next(filter(None, sizes)).pt

    def _styles(self, p):
        style = Paragraph(p, self.document._body).style
        while style is not None:
            yield style
            style = style.base_style

    def _check_height(self, p, pieces, height):
        if any(map(_has_fraction, pieces)) and (height is None or height.pt < FRACTION * self._size(p)):
            needed = math.ceil(Pt(FRACTION * self._size(p)).mm)
            given = "no fixed height" if height is None else f"{height.mm:.0f} mm"
            raise ValueError(f"a fraction needs a line or a row of {needed} mm, and this one has {given}: change it on the sheet")

    def _mark(self, title):
        """Writes the title above the header of every page, in a box that moves nothing."""
        [(_, headers), _] = read_text.headers_and_footers(self.document)
        done = []
        for number, header in enumerate(headers):
            # One that a section shares with the one before is done already, so this is a sheet without any: reading `_element` adds one.
            is_new = header.is_linked_to_previous
            root = header._element
            if root in done:
                continue
            done.append(root)
            if is_new:
                # An empty header must not need any room.
                root.replace(root.find(W + "p"), parse_xml(_paragraph_without_space("20", "exact")))
            root.find(W + "p").append(_box(title, FIRST_BOX + number))


def _box(title, number):
    width, height = Mm(80), Mm(8)
    box = parse_xml(f"""<w:r {nsdecls("w", "wp", "a")} xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
        xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><mc:AlternateContent><mc:Choice Requires="wps">
        <w:drawing><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="{number}" behindDoc="0" locked="0"
        layoutInCell="0" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="margin"><wp:align>right</wp:align>
        </wp:positionH><wp:positionV relativeFrom="page"><wp:posOffset>{Mm(5)}</wp:posOffset></wp:positionV>
        <wp:extent cx="{width}" cy="{height}"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:wrapNone/>
        <wp:docPr id="{number}" name="Lösung {number}"/><wp:cNvGraphicFramePr/><a:graphic>
        <a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr txBox="1"/>
        <wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{width}" cy="{height}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:noFill/></wps:spPr><wps:txbx><w:txbxContent><w:p><w:pPr><w:spacing w:before="0" w:after="0" w:line="240" w:lineRule="auto"/>
        <w:jc w:val="right"/></w:pPr></w:p></w:txbxContent></wps:txbx><wps:bodyPr lIns="0" tIns="0" rIns="0" bIns="0"/></wps:wsp>
        </a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice></mc:AlternateContent></w:r>""")
    p = next(box.iter(W + "p"))
    run = Paragraph(p, None).add_run(title)
    run.font.bold, run.font.size, run.font.color.rgb = True, Pt(14), COLOUR
    return box


def _paragraph_without_space(line, rule):
    return f"""<w:p {nsdecls("w")}><w:pPr><w:spacing w:before="0" w:after="0" w:line="{line}" w:lineRule="{rule}"/>
        <w:ind w:left="0" w:right="0" w:firstLine="0"/><w:jc w:val="left"/></w:pPr></w:p>"""


def _column(document):
    """The width of the text on the last pages, or of one column there."""
    page = document.sections[-1]
    width = page.page_width - page.left_margin - page.right_margin
    columns = page._sectPr.find(W + "cols")
    count = int(columns.get(W + "num", 1)) if columns is not None else 1
    space = Twips(int(columns.get(W + "space", COLUMN_SPACE.twips))) if count > 1 else 0
    return Emu((width - (count - 1) * space) // count)


def _inside(cell):
    """The width of the text in a cell. When the cell does not say its own in millimetres, the columns of the table do."""
    width = cell.width
    if width is None:
        columns = next(cell._tc.iterancestors(W + "tbl")).tblGrid.gridCol_lst
        widths = [column.w for column in columns[cell._tc.grid_offset:cell._tc.grid_offset + cell._tc.grid_span]]
        if len(widths) < cell._tc.grid_span or not all(widths):
            raise ValueError("the table does not say how wide this cell is: write into it with `document`")
        width = sum(widths)
    return Emu(width - 2 * CELL_MARGIN)


def _is_lines(block):
    caption = block.find(f"{W}tblPr/{W}tblCaption")
    return caption is not None and caption.get(W + "val") == LINES


def _is_diagonal(p, room):
    """Whether the room is in the table of this paragraph, but neither in its row nor in its column."""
    cell = next(p.iterancestors(W + "tc"), None)
    if cell is None:
        return False
    row = next(cell.iterancestors(W + "tr"))
    for other in room.iterancestors(W + "tc"):
        other_row = next(other.iterancestors(W + "tr"))
        if next(other_row.iterancestors(W + "tbl")) is next(row.iterancestors(W + "tbl")):
            return other_row is not row and other.grid_offset != cell.grid_offset
    return False


def _signs(p):
    """The elements with the text of a paragraph, without the text boxes in it."""
    for element in p.iter(W + "t", W + "tab", W + "br"):
        if element.getparent().tag == W + "r" and next(element.iterancestors(W + "p")) is p:
            yield element, element.text or "" if element.tag == W + "t" else "\n" if element.tag == W + "br" else "\t"


def _text(p):
    return "".join(text for _, text in _signs(p)) if p.tag == W + "p" else ""


def _words(block):
    """What a paragraph says without its gaps, also in formulas and with the marks for its pictures."""
    if block.tag != W + "p":
        return ""
    words = " ".join(GAP.sub(" ", read_text.text_of(block)).split())
    return words if _is_visible(words) else ""


def _key(text):
    """A text as it is compared: every gap has the same length, and spaces, invisible signs and the marks of headings do not count."""
    text = "".join(sign for sign in text if unicodedata.category(sign) != "Cf")
    return " ".join(GAP.sub("___", re.sub(r"^#+ ", "", text, flags=re.MULTILINE)).split())


def _ends(given, wanted):
    """The last paragraph of each place where paragraphs in a row have together exactly this text."""
    for first in range(len(given)):
        rest = wanted
        for p, text in given[first:]:
            if rest == text:
                yield p
            if not rest.startswith(text + " "):
                break
            rest = rest[len(text) + 1:]


def _is_visible(text):
    # Spaces, and signs that only control others, such as "\u200b".
    return any(unicodedata.category(sign)[0] not in "ZC" for sign in text)


def _check_visible(pieces):
    texts = [part if isinstance(part, str) else "".join(text.text or "" for text in part.iter(M + "t")) for piece in pieces for part in _parts(piece)]
    if not any(map(_is_visible, texts)):
        raise ValueError("this answer is empty: leave out what stays empty, and `save` names it")


def _cut(p, start, end):
    """Splits the runs of a paragraph so that these signs of its text have runs of their own, and returns those."""
    place, cut = 0, []
    for element, text in list(_signs(p)):
        first, last = max(start - place, 0), min(end - place, len(text))
        place += len(text)
        if first >= last:
            continue
        run = element.getparent()
        inside = [child for child in run if child.tag != W + "rPr"]
        number = inside.index(element)
        for others, rest, add in ((inside[:number], text[:first], run.addprevious), (inside[number + 1:], text[last:], run.addnext)):
            if not others and not rest:
                continue
            part = OxmlElement("w:r")
            if run.find(W + "rPr") is not None:
                part.append(copy.deepcopy(run.find(W + "rPr")))
            if rest:
                others.insert(len(others) if add == run.addprevious else 0, _t(rest))
            part.extend(others)
            add(part)
        run.replace(element, _t(text[first:last]))
        cut.append(run)
    return cut


def _t(text):
    element = OxmlElement("w:t")
    element.text = text
    element.set("{http://www.w3.org/XML/1998/namespace}space", "preserve")
    return element


def _format_of(p):
    """The format in which a paragraph goes on: that of its last text, or the one for a text that is still to come."""
    formats = p.findall(f"{W}r/{W}rPr") or p.findall(f"{W}pPr/{W}rPr")
    return formats[-1] if formats else None


def _runs(pieces, format=None, line=None):
    """The answer as it stands in the document, in its own colour. `line` is how a gap goes on below it."""
    runs = []
    if not any(isinstance(piece, str) for piece in pieces):
        # A formula without any text beside it would stand in the middle of the line.
        pieces = ["\u200b", *pieces]
    for piece in pieces:
        if isinstance(piece, str):
            run = OxmlElement("w:r")
            if format is not None:
                own = OxmlElement("w:rPr")
                own.extend(copy.deepcopy(child) for child in format if child.tag != W + "rPrChange")
                run.append(own)
            run.append(_t(piece))
            font = Run(run, None).font
            font.italic, font.color.rgb = True, COLOUR
            if line:
                font.underline = True
                under = run.find(f"{W}rPr/{W}u")
                under.set(W + "val", line)
                under.set(W + "color", "000000")
            runs.append(run)
            continue
        holder = Paragraph(OxmlElement("w:p"), None)
        add_formula(holder, *copy.deepcopy(_parts(piece)))
        [formula] = holder._p
        size = format.find(W + "sz") if format is not None else None
        for own in formula.iter(W + "rPr"):
            etree.SubElement(own, W + "color").set(W + "val", str(COLOUR))
            if size is not None:
                own.append(copy.deepcopy(size))
        runs.append(formula)
    return runs


def _parts(piece):
    return piece if isinstance(piece, tuple) else (piece,)


def _has_fraction(piece):
    return any(next(part.iter(M + "f"), None) is not None for part in _parts(piece) if not isinstance(part, str))


def _spread(pieces, rooms):
    """The pieces for each line, broken between words. A room is the width of a line in sizes of the font."""
    words = [(False, [])]
    for piece in pieces:
        for part in re.split(r"([ \n]+)", piece) if isinstance(piece, str) else [piece]:
            if isinstance(part, str) and part and not part.strip():
                words.append(("\n" in part, []))
            elif part != "":
                words[-1][1].append(part)
    lines, used = [[]], 0
    for begins, word in words:
        wide = sum(map(_ems, word))
        if begins or (lines[-1] and used + _ems(" ") + wide > rooms[min(len(lines), len(rooms)) - 1]):
            lines.append([])
            used = 0
        if lines[-1] and word:
            lines[-1].append(" ")
            used += _ems(" ")
        lines[-1].extend(word)
        used += wide
        if used > rooms[min(len(lines), len(rooms)) - 1]:
            raise ValueError("a part of the answer is wider than its line: shorten it, or make more room on the sheet")
    if len(lines) > len(rooms):
        raise ValueError(f"the answer needs {len(lines)} lines and there is room for {len(rooms)}: shorten it, or make more room on the sheet")
    return [_joined(line) for line in lines]


def _joined(line):
    """Without borders between texts that follow each other."""
    joined = []
    for piece in line:
        if isinstance(piece, str) and joined and isinstance(joined[-1], str):
            joined[-1] += piece
        else:
            joined.append(piece)
    return joined


def _ems(piece):
    """How wide a text or a formula is, in sizes of its font."""
    if isinstance(piece, str):
        return sum(map(_sign_width, piece))
    if isinstance(piece, tuple):
        return sum(map(_ems, piece))
    if piece.tag == M + "f":
        return max(_ems(part) for part in piece)
    if piece.tag == M + "t":
        return _ems(piece.text or "")
    return sum(map(_ems, piece)) + (ROOT if piece.tag == M + "rad" else 0)


def _sign_width(sign):
    global _font
    if sign in "_\u200b":
        # Half as wide as the font is high in most fonts, but not in Helvetica. A gap that is too short moves nothing to the next line.
        return UNDERSCORE if sign == "_" else 0
    if _font is None:
        from fontTools import afmLib
        [folder] = importlib.util.find_spec("matplotlib").submodule_search_locations
        _font = afmLib.AFM(f"{folder}/mpl-data/fonts/pdfcorefonts/Helvetica.afm")
    from fontTools.agl import UV2AGL
    name = UV2AGL.get(ord(sign), "space" if sign == "\u00a0" else "")
    return _font[name][1] / 1000 if _font.has_char(name) else UNKNOWN
