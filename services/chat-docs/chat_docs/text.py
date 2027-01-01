"""Bold and italic, marked as in Markdown."""

import re

# Not between letters or digits, so that 2*3*4 stays as it is. The limit of the length keeps long
# texts with many stars fast.
MARKS = re.compile(r"(?<![\w*])(\*{1,3})(?=[^\s*])(.{1,1000}?)(?<=\S)\1(?![\w*])", re.DOTALL)


def runs(text: str) -> list[tuple[str, bool, bool]]:
    """Pieces of the text, and whether each is bold and italic."""
    pieces, end = [], 0
    for match in MARKS.finditer(text):
        stars = len(match[1])
        pieces.append((text[end : match.start()], False, False))
        for inner, bold, italic in runs(match[2]):
            pieces.append((inner, bold or stars > 1, italic or stars != 2))
        end = match.end()
    pieces.append((text[end:], False, False))
    return [piece for piece in pieces if piece[0]]


def plain(text: str) -> str:
    return "".join(piece[0] for piece in runs(text))


def add_runs(paragraph, text: str) -> None:
    """For paragraphs of python-docx and python-pptx."""
    for piece, bold, italic in runs(text):
        run = paragraph.add_run()
        run.text = piece
        # None leaves it to the style.
        run.font.bold, run.font.italic = bold or None, italic or None


def short(text: str, length: int = 60) -> str:
    """One line for the outline."""
    line = " ".join(plain(text).split())
    return line if len(line) <= length else line[: length - 1].rstrip() + "…"


def count(number: int, one: str, many: str = "") -> str:
    return f"{number} {one if number == 1 else many or one + 's'}"
