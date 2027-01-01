"""The text of PDF and Office files, for models to read.

Users get these files from anywhere, so each one is read in a process of its own, with limits:
`python -m chat_docs.read` takes the file from stdin and writes its text to stdout.
"""

import resource
import subprocess
import sys
import zipfile
from collections.abc import Iterable, Iterator
from datetime import date, datetime, time
from io import BytesIO
from itertools import zip_longest
from typing import Any

# Half of the time that llama-chat waits by default, because another file can be in work before.
MAX_SECONDS = 30
MAX_MEMORY = 700 << 20
# What an archive may contain. A small one can hold gigabytes of zeros.
MAX_UNPACKED = 300 << 20
MAX_CHARS = 2_000_000
CUT = "\n[The rest is missing, because the file is too long.]"
# The process ends with this when the file is the reason.
REFUSED = 3

WORD = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
SKIPPED = {
    # The same content once more, for old programs.
    "{http://schemas.openxmlformats.org/markup-compatibility/2006}Fallback",
    f"{WORD}pPr",
    f"{WORD}rPr",
    # What was moved away from here.
    f"{WORD}moveFrom",
}


class Unreadable(Exception):
    """The text is for the user."""


def read(content: bytes) -> str:
    """The text of a file, from a process that cannot harm this one."""
    return isolated("chat_docs.read", content).decode()


def isolated(module: str, content: bytes) -> bytes:
    """What a module writes about a file, which it gets on stdin. It has to begin with `limit`."""
    try:
        done = subprocess.run(
            [sys.executable, "-m", module],
            input=content,
            capture_output=True,
            timeout=MAX_SECONDS,
            # Without the key of the server.
            env={"PYTHONUTF8": "1", "PYTHONDONTWRITEBYTECODE": "1"},
        )
    except subprocess.TimeoutExpired:
        raise Unreadable("It takes too long to read.") from None
    if done.returncode == REFUSED:
        raise Unreadable(done.stdout.decode())
    if done.returncode != 0:
        # The last line has the error, without the content of the file.
        reason = done.stderr.decode(errors="replace").strip().splitlines()[-1:]
        kind = reason[0].partition(":")[0] if reason else f"exit code {done.returncode}"
        raise Unreadable(f"It is damaged or too complex ({kind}).")
    return done.stdout


def limit() -> None:
    resource.setrlimit(resource.RLIMIT_AS, (MAX_MEMORY, MAX_MEMORY))
    resource.setrlimit(resource.RLIMIT_CPU, (MAX_SECONDS, MAX_SECONDS))


def main() -> None:
    limit()
    content = sys.stdin.buffer.read()
    try:
        out = extract(content)
    except Unreadable as reason:
        out = str(reason)
        code = REFUSED
    else:
        code = 0
    # Texts of files can have halves of characters.
    sys.stdout.buffer.write(out.encode(errors="replace"))
    sys.stdout.flush()
    sys.exit(code)


def extract(content: bytes) -> str:
    lines = pdf(content) if b"%PDF-" in content[:1024] else office(content)
    text = collect(lines)
    if not text.strip():
        raise Unreadable("It has no text.")
    return text


def collect(lines: Iterable[str]) -> str:
    out, left = [], MAX_CHARS
    for line in lines:
        if len(line) >= left:
            return "\n".join([*out, line[:left]]) + CUT
        left -= len(line) + 1
        out.append(line)
    return "\n".join(out)


def pdf(content: bytes) -> Iterator[str]:
    from pypdf import PasswordType, PdfReader

    reader = PdfReader(BytesIO(content))
    # Many files only forbid changes, and open with an empty password.
    if reader.is_encrypted and reader.decrypt("") == PasswordType.NOT_DECRYPTED:
        raise Unreadable("It is protected by a password.")
    has_text = False
    for number, page in enumerate(reader.pages, 1):
        text = page.extract_text().strip()
        has_text = has_text or bool(text)
        yield f"## Page {number}\n\n{text or '[No text]'}\n"
    if not has_text:
        raise Unreadable("Its pages are pictures without text. Attach them as pictures instead.")


def names_in(content: bytes) -> set[str]:
    """The parts of an archive that is not too large."""
    try:
        with zipfile.ZipFile(BytesIO(content)) as archive:
            entries = archive.infolist()
    except zipfile.BadZipFile:
        raise Unreadable("It is damaged.") from None
    if sum(entry.file_size for entry in entries) > MAX_UNPACKED:
        raise Unreadable("It is too large.")
    return {entry.filename for entry in entries}


def office(content: bytes) -> Iterator[str]:
    names = names_in(content)
    for main_part, reader in [
        ("word/document.xml", document),
        ("xl/workbook.xml", workbook),
        ("ppt/presentation.xml", deck),
    ]:
        if main_part in names:
            return reader(content)
    raise Unreadable("It is an archive. Attach the files in it one by one.")


# Documents


def document(content: bytes) -> Iterator[str]:
    from docx import Document

    source = Document(BytesIO(content))
    levels = {}
    for style in source.styles:
        name = (style.name or "").lower()
        if name == "title":
            levels[style.style_id] = 1
        elif name.startswith("heading ") and name[8:].isdecimal():
            levels[style.style_id] = min(int(name[8:]), 6)
    yield from blocks(source.element.body, levels)


def blocks(parent, levels: dict[str, int]) -> Iterator[str]:
    for child in parent:
        if child.tag == f"{WORD}p":
            text = paragraph(child).strip()
            if text:
                yield mark(child, levels) + text + "\n"
        elif child.tag == f"{WORD}tbl":
            for row in child.iter(f"{WORD}tr"):
                # Rows of a table in a table are in the cell already.
                if next(row.iterancestors(f"{WORD}tbl")) is child:
                    yield line(cell_text(cell, levels) for cell in cells(row))
            yield ""
        elif child.tag not in SKIPPED:
            # Such as a field for a form around paragraphs.
            yield from blocks(child, levels)


def cells(row) -> Iterator[Any]:
    for child in row:
        if child.tag == f"{WORD}tc":
            yield child
        elif child.tag not in SKIPPED:
            yield from cells(child)


def cell_text(cell, levels: dict[str, int]) -> str:
    return " ".join(" ".join(blocks(cell, levels)).split())


def mark(source, levels: dict[str, int]) -> str:
    style = source.find(f"{WORD}pPr/{WORD}pStyle")
    level = levels.get(style.get(f"{WORD}val")) if style is not None else None
    if level:
        return "#" * level + " "
    is_item = source.find(f"{WORD}pPr/{WORD}numPr") is not None
    is_item = is_item or (style is not None and style.get(f"{WORD}val", "").startswith("List"))
    return "- " if is_item else ""


def paragraph(source) -> str:
    out = []
    for child in source:
        if child.tag == f"{WORD}t":
            out.append(child.text or "")
        elif child.tag == f"{WORD}tab":
            out.append("\t")
        elif child.tag in (f"{WORD}br", f"{WORD}cr"):
            out.append("\n")
        elif child.tag not in SKIPPED:
            out.append(paragraph(child))
    return "".join(out)


# Workbooks


def workbook(content: bytes) -> Iterator[str]:
    from openpyxl import load_workbook
    from openpyxl.utils import get_column_letter

    formulas = load_workbook(BytesIO(content), read_only=True)
    results = load_workbook(BytesIO(content), read_only=True, data_only=True)
    for sheet, values in zip(formulas.worksheets, results.worksheets, strict=True):
        # Some programs write wrong ones, and then rows would be missing.
        sheet.reset_dimensions()
        values.reset_dimensions()
        hidden = "" if sheet.sheet_state == "visible" else " (hidden)"
        yield f'## Sheet "{sheet.title}"{hidden}\n'
        width = 0
        rows = zip_longest(
            sheet.iter_rows(values_only=True), values.iter_rows(values_only=True), fillvalue=()
        )
        for number, (row, result) in enumerate(rows, 1):
            texts = [cell(*pair) for pair in zip_longest(row, result)]
            while texts and not texts[-1]:
                texts.pop()
            if not texts:
                continue
            if len(texts) > width:
                # Again when a later row has more, so that formulas can be followed.
                width = len(texts)
                yield line(["row", *(get_column_letter(x) for x in range(1, width + 1))])
            yield line([str(number), *texts])
        yield "" if width else "[Empty]\n"


def cell(value: Any, result: Any) -> str:
    # Formulas for several cells are objects.
    formula = getattr(value, "text", value)
    if isinstance(formula, str) and formula.startswith("=") and formula != result:
        # Programs without a calculator, such as ours, leave the result out.
        return formula if result is None else f"{plain(result)} ({formula})"
    return plain(value)


def plain(value: Any) -> str:
    if value is None:
        return ""
    if isinstance(value, float):
        return f"{value:.15g}"
    if isinstance(value, datetime) and value.time() == time():
        return value.date().isoformat()
    if isinstance(value, datetime | date):
        return value.isoformat(" ") if isinstance(value, datetime) else value.isoformat()
    return " ".join(str(value).split())


# Decks


def deck(content: bytes) -> Iterator[str]:
    from pptx import Presentation

    for number, slide in enumerate(Presentation(BytesIO(content)).slides, 1):
        yield f"## Slide {number}\n"
        for shape in slide.shapes:
            yield from shape_text(shape)
        if slide.has_notes_slide and (notes := slide.notes_slide.notes_text_frame):
            text = notes.text.strip()
            if text:
                yield f"Notes: {text}\n"


def shape_text(shape) -> Iterator[str]:
    if hasattr(shape, "shapes"):
        for inner in shape.shapes:
            yield from shape_text(inner)
    elif getattr(shape, "has_table", False):
        for row in shape.table.rows:
            yield line(" ".join(cell.text.split()) for cell in row.cells)
        yield ""
    elif getattr(shape, "has_chart", False):
        yield from chart(shape.chart)
    elif shape.has_text_frame:
        text = "\n".join(
            "  " * part.level + part.text.replace("\v", "\n")
            for part in shape.text_frame.paragraphs
            if part.text.strip()
        )
        if text:
            yield text + "\n"


def chart(source) -> Iterator[str]:
    if source.has_title and source.chart_title.has_text_frame:
        yield f"Chart: {source.chart_title.text_frame.text}"
    else:
        yield "Chart:"
    for plot in source.plots:
        yield line(["", *(str(label) for label in plot.categories)])
        for series in plot.series:
            yield line([series.name, *(plain(value) for value in series.values)])
    yield ""


def line(texts: Iterable[str]) -> str:
    return " | ".join(texts)


if __name__ == "__main__":
    main()
