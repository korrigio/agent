"""Real formulas for Word and PowerPoint, which the teacher can edit there.

    from formula import add_formula, frac, root, sub, sup
    add_formula(document.add_paragraph(), "E = ", frac("U", "d"))
    add_formula(text_frame.paragraphs[0], "s = ", frac("1", "2"), "a", sup("t", "2"))

The parts of a formula are texts and the results of the functions below, which can contain each other.
"""
from lxml import etree

M = "http://schemas.openxmlformats.org/officeDocument/2006/math"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
A14 = "http://schemas.microsoft.com/office/drawing/2010/main"
W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"


def _element(name, *children):
    element = etree.Element(f"{{{M}}}{name}", nsmap={"m": M})
    element.extend(children)
    return element


def _parts(parts):
    for part in parts if isinstance(parts, (list, tuple)) else [parts]:
        if isinstance(part, etree._Element):
            yield part
        else:
            text = _element("t")
            text.text = str(part)
            text.set("{http://www.w3.org/XML/1998/namespace}space", "preserve")
            yield _element("r", text)


def frac(above, below):
    return _element("f", _element("num", *_parts(above)), _element("den", *_parts(below)))


def sup(base, exponent):
    return _element("sSup", _element("e", *_parts(base)), _element("sup", *_parts(exponent)))


def sub(base, index):
    return _element("sSub", _element("e", *_parts(base)), _element("sub", *_parts(index)))


def root(content):
    hidden = _element("degHide")
    hidden.set(f"{{{M}}}val", "1")
    return _element("rad", _element("radPr", hidden), _element("deg"), _element("e", *_parts(content)))


def add_formula(paragraph, *parts):
    """Adds a formula to the end of a paragraph of python-docx or python-pptx."""
    formula = _element("oMath", *_parts(parts))
    if paragraph._p.tag == f"{{{W}}}p":
        # Without its font, Word shows the formula upright in the font of the text.
        for run in formula.iter(f"{{{M}}}r"):
            properties = etree.SubElement(run, f"{{{W}}}rPr", nsmap={"w": W})
            fonts = etree.SubElement(properties, f"{{{W}}}rFonts")
            for kind in ("ascii", "hAnsi"):
                fonts.set(f"{{{W}}}{kind}", "Cambria Math")
            run.insert(0, properties)
        paragraph._p.append(formula)
        return
    for run in formula.iter(f"{{{M}}}r"):
        properties = etree.SubElement(run, f"{{{A}}}rPr", nsmap={"a": A})
        etree.SubElement(properties, f"{{{A}}}latin").set("typeface", "Cambria Math")
        run.insert(0, properties)
    holder = etree.Element(f"{{{A14}}}m", nsmap={"a14": A14})
    holder.append(formula)
    end = paragraph._p.find(f"{{{A}}}endParaRPr")
    if end is None:
        paragraph._p.append(holder)
    else:
        end.addprevious(holder)
