"""Runs the Office scripts in this folder from the agent's own code.

    import office
    office.run("pptx_read", "Globus.pptx", "--outline")

is what `python pptx_read.py Globus.pptx --outline` would be. The result is printed.
"""
import importlib
import io
import sys
import zipfile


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
    with zipfile.ZipFile(path) as show, zipfile.ZipFile(copy, "w") as deck:
        for part in show.infolist():
            content = show.read(part)
            if part.filename == "[Content_Types].xml":
                content = content.replace(b"presentationml.slideshow.main", b"presentationml.presentation.main")
            deck.writestr(part, content)
    return Presentation(copy)
