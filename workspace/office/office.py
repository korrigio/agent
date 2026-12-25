"""Runs the Office scripts in this folder from the agent's own code.

    import office
    office.run("pptx_read", "Globus.pptx", "--outline")

is what `python pptx_read.py Globus.pptx --outline` would be. The result is printed.
"""
import importlib
import io
import sys
import zipfile

# How the main part of a file is marked, and that of an ordinary document.
ORDINARY = {
    b"wordprocessingml.template.main": b"wordprocessingml.document.main",
    b"presentationml.template.main": b"presentationml.presentation.main",
    b"presentationml.slideshow.main": b"presentationml.presentation.main",
}


def run(script, *arguments):
    module = importlib.import_module(script)
    before = sys.argv
    sys.argv = [f"{script}.py", *map(str, arguments)]
    try:
        code = module.main()
    except SystemExit as ended:
        code = ended.code
    finally:
        sys.argv = before
    if code:
        raise RuntimeError(f"{script} failed: {code}")


def open_presentation(path):
    """Like `pptx.Presentation`, which refuses slide shows (.ppsx). Save a changed one as .pptx."""
    from pptx import Presentation
    if not path.lower().endswith(".ppsx"):
        return Presentation(path)
    copy = io.BytesIO()
    as_document(path, copy)
    return Presentation(copy)


def as_document(path, to):
    """Copies a slide show or a template as an ordinary document. Only a mark in the file is different."""
    with zipfile.ZipFile(path) as given, zipfile.ZipFile(to, "w", zipfile.ZIP_DEFLATED) as document:
        for part in given.infolist():
            content = given.read(part)
            if part.filename == "[Content_Types].xml":
                for kind, ordinary in ORDINARY.items():
                    content = content.replace(kind, ordinary)
            document.writestr(part, content)
