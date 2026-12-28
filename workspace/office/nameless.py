"""Takes the names of its authors out of a copy of a document, before the teacher gives it to a colleague.

    import nameless
    nameless.copy("datei.docx", "fertig.docx")

What stands in the document itself stays: only the teacher knows whether it belongs there. A kind of file that is not in `KINDS`
is refused. `WITH_NAMES` in `src-tauri/src/agent/lesson.rs` has the same kinds.
"""
import io
import re
import struct
import zipfile

from lxml import etree

# What Office itself writes when somebody has their name removed.
AUTHOR = "Autor"
PACKAGES = ("docx", "pptx", "ppsx", "xlsx", "odt", "odp", "ods", "ggb")
KINDS = (*PACKAGES, "pdf")

# Attributes that always name a person, and those that do it only in some elements.
NAMING = {"author": AUTHOR, "userName": AUTHOR, "refreshedBy": AUTHOR, "initials": "A", "userId": AUTHOR, "providerId": "None"}
NAMING_IN = {
    "displayName": ("person",),
    "name": ("cmAuthor", "author", "chgData"),
}
# Elements whose text names a person.
NAMED = {"author": AUTHOR, "creator": AUTHOR, "initial-creator": AUTHOR, "printed-by": AUTHOR, "creator-initials": "A", "sender-initials": "A"}
# Elements of which nothing is needed: everything about a document as a whole, and lists of people.
EMPTIED = ("coreProperties", "people", "UserInfo")
# "Properties" is also the name of other things.
PROPERTIES = re.compile("(extended|custom)-?properties$", re.IGNORECASE)
# A place on somebody's computer, which often has their name in it. The name of the file stays.
OWN_PLACE = re.compile(r'(?<![\w.])(?:file:/+|[A-Za-z]:\\|\\\\|/Users/|/home/)[^"]*[\\/]')


def _is_emptied(name, namespace):
    if name == "Properties":
        return bool(PROPERTIES.search(namespace))
    return name in EMPTIED or (name == "meta" and ":office:" in namespace)


def _without_names(content):
    root = etree.fromstring(content, etree.XMLParser(resolve_entities=False, no_network=True, huge_tree=True))
    is_changed = False
    for element in root.iter(etree.Element):
        name, namespace = etree.QName(element).localname, etree.QName(element).namespace or ""
        if _is_emptied(name, namespace):
            is_changed = is_changed or len(element) > 0
            for child in list(element):
                element.remove(child)
            continue
        if name in NAMED and element.text and element.text.strip():
            element.text, is_changed = NAMED[name], True
        # The instruction of a field in Word, for example of a linked picture.
        if name == "instrText" and OWN_PLACE.search(element.text or ""):
            element.text, is_changed = OWN_PLACE.sub("", element.text), True
        for key, value in element.items():
            attribute = etree.QName(key).localname
            new = OWN_PLACE.sub("", value, count=1) if OWN_PLACE.match(value) else value
            if attribute in NAMING:
                new = NAMING[attribute]
            elif name in NAMING_IN.get(attribute, ()):
                new = AUTHOR
            if new != value:
                element.set(key, new)
                is_changed = True
    # What has no names stays as it is, byte for byte.
    return etree.tostring(root.getroottree(), xml_declaration=True, encoding="UTF-8", standalone=True) if is_changed else content


def _upright(turned):
    """The only note of a camera that is needed: how the picture has to be turned."""
    note = b"Exif\0\0MM\0*\0\0\0\x08" + struct.pack(">HHHIHHI", 1, 0x0112, 3, 1, turned, 0, 0)
    return b"\xff\xe1" + struct.pack(">H", len(note) + 2) + note


def _without_camera(jpeg):
    """A JPEG without what the camera and programs have noted in it, for example the place and the photographer."""
    from PIL import Image
    try:
        turned = Image.open(io.BytesIO(jpeg)).getexif().get(0x0112, 1)
    except Exception:
        # Office cannot show it either.
        turned = 1
    parts, at = [jpeg[:2]], 2
    if turned in range(2, 9):
        parts.append(_upright(turned))
    while jpeg[at:at + 1] == b"\xff" and at + 4 <= len(jpeg):
        kind, length = jpeg[at + 1], struct.unpack(">H", jpeg[at + 2:at + 4])[0]
        # Between two parts there can be more of these.
        if kind == 0xff:
            at += 1
            continue
        # The picture itself begins.
        if kind == 0xda:
            break
        # Notes of cameras and programs, and comments.
        if kind not in (0xe1, 0xed, 0xfe):
            parts.append(jpeg[at:at + 2 + length])
        at += 2 + length
    return b"".join(parts) + jpeg[at:]


def _package(content):
    cleaned = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(content)) as old, zipfile.ZipFile(cleaned, "w") as new:
        # The order and the way in which each part is stored matter for some kinds.
        for part in old.infolist():
            if part.is_dir():
                continue
            inside, ending = old.read(part), part.filename.rsplit(".", 1)[-1].lower()
            if ending in ("xml", "rels", "psmdcp") and inside.strip():
                inside = _without_names(inside)
            elif ending in PACKAGES:
                inside = _package(inside)
            elif inside.startswith(b"\xff\xd8"):
                inside = _without_camera(inside)
            about = zipfile.ZipInfo(part.filename)
            about.compress_type = part.compress_type
            new.writestr(about, inside)
    return cleaned.getvalue()


def _forget_in(thing):
    """Everything about somebody in an object of a PDF and in those that stand directly in it."""
    from pypdf.generic import ArrayObject, DictionaryObject, TextStringObject
    if isinstance(thing, ArrayObject):
        for one in thing:
            _forget_in(one)
    if not isinstance(thing, DictionaryObject):
        return
    for note in ("/Metadata", "/PieceInfo"):
        thing.pop(note, None)
    # The name of whoever has written a remark. In a form it is the name of the field.
    if "/T" in thing and "/Rect" in thing and thing.get("/Subtype") != "/Widget":
        thing[next(key for key in thing if key == "/T")] = TextStringObject(AUTHOR)
    for one in thing.values():
        _forget_in(one)


def _pdf(content):
    from pypdf import PdfReader, PdfWriter
    reader = PdfReader(io.BytesIO(content))
    if reader.is_encrypted:
        # Without its protection it would be another document.
        raise PermissionError("locked")
    writer = PdfWriter(clone_from=reader)
    writer.metadata = None
    for thing in writer._objects:
        # What it only refers to has its own turn.
        _forget_in(thing)
    # What nothing needs any more would still stand in the file.
    writer.compress_identical_objects(remove_duplicates=False, remove_unreferenced=True)
    cleaned = io.BytesIO()
    writer.write(cleaned)
    return cleaned.getvalue()


def copy(path, to):
    ending = path.rsplit(".", 1)[-1]
    if ending not in KINDS:
        raise ValueError(f"names cannot be taken out of .{ending}")
    with open(path, "rb") as file:
        content = file.read()
    content = _pdf(content) if ending == "pdf" else _package(content)
    with open(to, "wb") as file:
        file.write(content)
