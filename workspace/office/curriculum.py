"""Reads a curriculum once for the app, which then searches in the text of its pages.

    import curriculum
    curriculum.prepare("lehrplan.pdf", "lehrplan.json")

writes {"contents": the table of contents, "pages": [the text of each page]}. A text file has no pages and is divided into
parts instead.
"""
import json
import re

import read_text

# Fewer bookmarks often only name the files from which a document was put together.
ENOUGH_BOOKMARKS = 5
# A printed table of contents stands among the first pages, and most of its lines end with a number.
BEGINNING = 15
ENOUGH_LINES = 5
ENDS_WITH_NUMBER = re.compile(r"\S.*[\s.…]\d{1,4}\s*$")
MOST_CONTENTS = 12_000
# About one page of a book.
PART = 3_000


def _bookmarks(reader):
    def walk(entries, level):
        for entry in entries:
            if isinstance(entry, list):
                yield from walk(entry, level + 1)
            elif (page := reader.get_destination_page_number(entry)) is not None and page >= 0:
                yield f"{'  ' * level}{read_text.clean(str(entry.title))}: page {page + 1}"

    try:
        return list(walk(reader.outline, 0))
    except Exception as error:
        # The pages can be fine all the same.
        print(f"the bookmarks cannot be read: {type(error).__name__}: {error}")
        return []


def _printed(pages):
    found = []
    for number, page in enumerate(pages[:BEGINNING], 1):
        lines = [line for line in page.split("\n") if line.strip()]
        with_number = sum(bool(ENDS_WITH_NUMBER.match(line)) for line in lines)
        if with_number >= ENOUGH_LINES and with_number * 2 >= len(lines):
            found.append(f"(This stands on page {number}, with the numbers that are printed on the pages.)\n{page}")
    return found


def _pdf(path):
    from pypdf import PdfReader
    reader = PdfReader(path)
    pages = read_text.pages_of(reader)
    bookmarks = _bookmarks(reader)
    contents = bookmarks if len(bookmarks) >= ENOUGH_BOOKMARKS else _printed(pages)
    return "\n".join(contents), pages


def _parts(text):
    """Parts that end where a paragraph ends, unless it is too long for one."""
    part = ""
    for paragraph in text.split("\n"):
        pieces = [paragraph[at:at + PART] for at in range(0, len(paragraph), PART)] or [""]
        for piece in pieces:
            if part and len(part) + len(piece) > PART:
                yield part.strip()
                part = ""
            part += f"{piece}\n"
    yield part.strip()


def prepare(path, to):
    if path.endswith(".pdf"):
        contents, pages = _pdf(path)
    else:
        contents, pages = "", list(filter(None, _parts(read_text.clean(read_text.text(path)))))
    with open(to, "w", encoding="utf-8") as file:
        json.dump({"contents": contents[:MOST_CONTENTS], "pages": pages}, file, ensure_ascii=False)
