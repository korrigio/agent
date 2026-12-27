"""The language in which Word and PowerPoint check a text. German is set without asking; only a text in another language is marked:

    import language
    language.mark(sheet.paragraphs[3], "en-GB")    # also a piece of text, a cell, a table, a shape, a slide or the whole document

`python-docx` and `python-pptx` begin with an American document, so every German word would get a red line.
"""
import collections
import io
import re
import zipfile

from lxml import etree

# With the braces that lxml wants around them.
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
A = "{http://schemas.openxmlformats.org/drawingml/2006/main}"

GERMAN = "de-DE"
# What the empty documents of `python-docx` and `python-pptx` say.
AMERICAN = "en-US"
# Parts with the look and the settings. Their language counts for every text without its own.
BASE = re.compile(r"/(styles|stylesWithEffects|settings|presentation|slideMasters/.*|slideLayouts/.*|notesMasters/.*)\.xml$")
# In the description of a file that began as an empty document of one of the two, also after the teacher has changed it.
OWN = re.compile(rb"generated (by python-docx|using python-pptx)")
# Common words that the other languages here do not have.
WORDS = {
    GERMAN: "der das und ist nicht ein eine einen mit für von auf wie dem den im zu sind wird oder bei aus dein deine "
            "aufgabe klasse datum nenne erkläre beschreibe berechne",
    "en-GB": "the and is of to with are you your what how this that from or by which task class date write read",
    "fr-FR": "le les et est une dans pour avec vous sur sont qui au ou du",
    "es-ES": "el los las y para por del está son con cómo qué",
    "it-IT": "il gli della di che per sono nel è come cosa",
}
WORDS = {language: set(words.split()) for language, words in WORDS.items()}


def mark(target, language):
    """Says in which language a text is, for example "en-GB", "fr-FR" or "es-ES". Call it when the text is written."""
    if not re.fullmatch(r"[a-z]{2,3}-[A-Z]{2}", language):
        raise ValueError(f'"{language}" is no language like "en-GB"')
    for root in _roots(target):
        for run in root.iter(W + "r"):
            _set_in_word(_format_of(run), language)
        for run in root.iter(A + "r", A + "fld"):
            _format_of(run).set("lang", language)
        for end in root.iter(A + "endParaRPr"):
            end.set("lang", language)


def finish(paths):
    """For the app, after the agent's program: sets German in files that began as an empty document. All others stay as they are."""
    for path in paths:
        try:
            _finish(path)
        except Exception as error:
            print(f"The language of {path} could not be set: {type(error).__name__} {error}")


def follow_text(document):
    """For a template: German, or the language of its text, where it says English only because of the program that made it."""
    parts = [(str(part.partname), part._element) for part in document.part.package.iter_parts() if hasattr(part, "_element")]
    base = [root for name, root in parts if BASE.search(name)]
    rest = [root for name, root in parts if not BASE.search(name)]
    own, inherited, others = [], [], []
    for text, language, is_own in _texts(base, rest):
        (others if not _is_english(language) else own if is_own else inherited).append(text)
    usual = _language_of(inherited) or _language_of(others or own) or GERMAN
    if not _is_english(usual):
        _exchange(base, _is_english, usual)
    # Single English words between texts in another language say nothing here, but somebody has marked them.
    real = _language_of(own) or (None if others else usual)
    if real and not _is_english(real):
        _exchange(rest, _is_english, real)


def fill_slides(deck):
    """For a presentation from a template: new slides and charts get its language."""
    charts = [chart for slide in _slides(deck) for chart in _charts(slide)]
    for chart in charts:
        _forget_copied(chart)
    parts = [part._element for part in deck.part.package.iter_parts() if hasattr(part, "_element")]
    _fill([slide._element for slide in _slides(deck)] + charts, _default([deck.element]) or _commonest(parts) or GERMAN)


def _fill(roots, language):
    """PowerPoint wants the language at every piece of text. Those that already have one keep it."""
    for root in roots:
        for run in root.iter(A + "r", A + "fld"):
            _format_of(run)
        for format in root.iter(A + "rPr", A + "endParaRPr"):
            if format.get("lang") is None:
                format.set("lang", language)


def _finish(path):
    with zipfile.ZipFile(path) as package:
        if "docProps/core.xml" not in package.namelist() or not OWN.search(package.read("docProps/core.xml")):
            return
        parts = [(info, package.read(info)) for info in package.infolist()]
    roots = {info.filename: etree.fromstring(content) for info, content in parts
             if re.fullmatch(r"(word|ppt)/.*\.xml", info.filename)}
    before = {name: etree.tostring(root) for name, root in roots.items()}
    base = [root for name, root in roots.items() if BASE.search(f"/{name}")]
    _exchange(base, _is_american, GERMAN)
    if "ppt/presentation.xml" in roots:
        slides = [root for name, root in roots.items() if name.startswith(("ppt/slides/", "ppt/notesSlides/", "ppt/charts/"))]
        for root in slides:
            _forget_copied(root)
        _fill(slides, _default([roots["ppt/presentation.xml"]]) or GERMAN)
    changed = {name: etree.tostring(root, xml_declaration=True, encoding="UTF-8", standalone=True)
               for name, root in roots.items() if etree.tostring(root) != before[name]}
    if changed:
        # The file is only touched when the new one is complete.
        whole = io.BytesIO()
        with zipfile.ZipFile(whole, "w", zipfile.ZIP_DEFLATED) as package:
            for info, content in parts:
                package.writestr(info, changed.get(info.filename, content))
        with open(path, "wb") as file:
            file.write(whole.getbuffer())


def _forget_copied(root):
    """A footer or a slide number from the layout brings the American of the empty presentation, and so does every new chart."""
    for p in root.iter(A + "p"):
        if any(run.get("lang") == AMERICAN for run in p.iterfind(f"{A}r/{A}rPr")):
            continue
        for format in [*p.iterfind(f"{A}fld/{A}rPr"), *p.iterfind(A + "endParaRPr")]:
            if format.get("lang") == AMERICAN:
                del format.attrib["lang"]


def _exchange(roots, is_wrong, language):
    for root in roots:
        for element in root.iter(etree.Element):
            name = W + "val" if element.tag in (W + "lang", W + "themeFontLang") else "lang"
            if element.tag.startswith((W, A)) and is_wrong(element.get(name)):
                element.set(name, language)


def _is_american(language):
    return language == AMERICAN


def _is_english(language):
    return language is not None and language.lower().split("-")[0] == "en"


def _language_of(texts):
    """The language of these texts, or None when they do not say it."""
    words = re.findall(r"\w+", " ".join(texts).lower())
    found = {language: sum(word in known for word in words) for language, known in WORDS.items()}
    best = max(found, key=found.get)
    return best if list(found.values()).count(found[best]) == 1 else None


def _texts(base, rest):
    """Every text with its language and whether it has that itself."""
    styles = {style.get(W + "styleId"): style for root in base for style in root.iter(W + "style")}
    normal = next((id for id, style in styles.items() if style.get(W + "type") == "paragraph" and style.get(W + "default") in ("1", "true")), None)
    default = _default(base)

    def of_style(id):
        seen = set()
        while id in styles and id not in seen:
            seen.add(id)
            language = _value(styles[id], f"{W}rPr/{W}lang")
            if language:
                return language
            id = _value(styles[id], W + "basedOn")
        return None

    for root in rest:
        for run in root.iter(W + "r", A + "r"):
            text = "".join(run.itertext(W + "t", A + "t"))
            if not any(sign.isalpha() for sign in text):
                continue
            if run.tag == A + "r":
                format = run.find(A + "rPr")
                own = None if format is None else format.get("lang")
                yield text, own or default, own is not None
                continue
            own = _value(run, f"{W}rPr/{W}lang")
            p = next(run.iterancestors(W + "p"), None)
            style = normal if p is None else _value(p, f"{W}pPr/{W}pStyle") or normal
            yield text, own or of_style(_value(run, f"{W}rPr/{W}rStyle")) or of_style(style) or default, own is not None


def _value(element, path):
    found = element.find(path)
    return None if found is None else found.get(W + "val")


def _default(roots):
    """The language of a text that says nothing itself."""
    for root in roots:
        language = _value(root, f"{W}docDefaults/{W}rPrDefault/{W}rPr/{W}lang")
        if language:
            return language
        if etree.QName(root).localname == "presentation":
            return next((format.get("lang") for format in root.iter(A + "defRPr") if format.get("lang")), None)
    return None


def _commonest(roots):
    """The language that most pieces of text in PowerPoint have, or None."""
    found = collections.Counter(format.get("lang") for root in roots for format in root.iter(A + "rPr") if format.get("lang"))
    return found.most_common(1)[0][0] if found else None


def _slides(deck):
    for slide in deck.slides:
        yield slide
        if slide.has_notes_slide:
            yield slide.notes_slide


def _charts(slide):
    """The charts of a slide are files of their own beside it."""
    return [rel.target_part._element for rel in slide.part.rels.values() if rel.reltype.endswith("/chart")]


def _roots(target):
    if hasattr(target, "slides"):
        return [root for slide in _slides(target) for root in _roots(slide)]
    if hasattr(target, "slide_layout") or hasattr(target, "notes_text_frame"):
        return [target._element, *_charts(target)]
    if getattr(target, "has_chart", False):
        return [target._element, *_roots(target.chart)]
    if hasattr(target, "sections"):
        from docx_common import iter_part_roots
        return list(iter_part_roots(target))
    for name in ("_element", "_r", "_tc", "_tbl", "_chartSpace"):
        if hasattr(target, name):
            return [getattr(target, name)]
    raise ValueError("only a text, a cell, a table, a shape, a slide or a document can be marked")


def _format_of(run):
    """The format of a piece of text, which has to stand before the text."""
    name = f"{{{etree.QName(run).namespace}}}rPr"
    format = run.find(name)
    if format is None:
        format = run.makeelement(name)
        run.insert(0, format)
    return format


def _set_in_word(format, language):
    element = format.find(W + "lang")
    if element is None:
        element = format.makeelement(W + "lang")
        # Word wants the order of the format.
        later = [child for child in format if child.tag in {W + name for name in ("eastAsianLayout", "specVanish", "oMath", "rPrChange")}]
        if later:
            later[0].addprevious(element)
        else:
            format.append(element)
    element.set(W + "val", language)
