"""The tools that show what the text of a file leaves out: formats, styles, layouts, comments.

Like `read`, they open files that users get from anywhere, so each one is read in a process of its
own, with limits: `python -m chat_docs.details` takes one line of JSON and the file from stdin, and
writes a text to stdout.
"""

import json
import logging
import sys
import warnings
from collections.abc import Iterable, Iterator
from dataclasses import dataclass
from io import BytesIO
from typing import Annotated, Any

from pydantic import BaseModel, Field, ValidationError

from .edit import KINDS, the_file, with_file
from .matching import NotPossible
from .model import Strict, Text
from .read import REFUSED, Unreadable, isolated, limit, names_in
from .text import count
from .tools import Refused, explain

# What a model gets at once. llama-chat gives it as much of a file with a message.
MAX_SHOWN = 40_000
MAX_NOTES = 100
# In English Metric Units.
CENTIMETER = 360_000


class WorkbookPart(Strict):
    sheet: Annotated[
        Text | None, Field(description="Its name. null: only a list of the sheets")
    ] = None
    cells: Annotated[
        str | None,
        Field(
            pattern=r"^[A-Z]{1,3}[1-9][0-9]{0,6}:[A-Z]{1,3}[1-9][0-9]{0,6}$",
            description="Only this area of the sheet, such as A1:H40. null: all of it",
        ),
    ] = None


class DocumentPart(Strict):
    start: Annotated[int, Field(ge=0, description="How many characters to skip, to read on")] = 0


class DeckPart(Strict):
    slide: Annotated[int | None, Field(ge=1, description="Only this slide. null: all")] = None


@dataclass(frozen=True)
class Reader:
    suffix: str
    description: str
    model: type[BaseModel]
    arguments: dict[str, Any]

    @property
    def name(self) -> str:
        return f"read_{self.suffix}"

    def example(self) -> str:
        """Without the file, for which a client can have another form."""
        return json.dumps(self.arguments)

    def schema(self) -> dict[str, Any]:
        return with_file(self.model)


READERS = [
    Reader(
        "xlsx",
        "Shows a sheet of an Excel workbook with its number formats, colors, widths, joined cells, "
        "filters, conditional formats, lists for input, comments and names.",
        WorkbookPart,
        {"sheet": "May", "cells": "A1:H40"},
    ),
    Reader(
        "docx",
        "Shows a Word document with the style of each paragraph, its page size, headers, footers, "
        "comments, notes and pictures.",
        DocumentPart,
        {"start": 0},
    ),
    Reader(
        "pptx",
        "Shows the slides of a PowerPoint presentation with their layouts, and each text, table, "
        "chart and picture with its place and size.",
        DeckPart,
        {"slide": 2},
    ),
]


def run(reader: Reader, arguments: dict[str, Any]) -> str:
    arguments = dict(arguments)
    _, content = the_file(arguments.pop("file", None))
    try:
        reader.model.model_validate(arguments)
    except ValidationError as error:
        problems = explain(error).partition("\n")[2]
        raise Refused(
            f"Correct this and call the tool again:\n{problems}\n"
            f"The form of right arguments, besides file: {reader.example()}"
        ) from None
    order = json.dumps({"suffix": reader.suffix, "arguments": arguments}).encode()
    try:
        return isolated("chat_docs.details", order + b"\n" + content).decode()
    except Unreadable as reason:
        raise Refused(str(reason)) from None


def main() -> None:
    limit()
    # Only the last line of stderr counts, which is that of an error.
    warnings.simplefilter("ignore")
    logging.disable()
    order, _, content = sys.stdin.buffer.read().partition(b"\n")
    try:
        order = json.loads(order)
        out, code = show(order["suffix"], order["arguments"], content), 0
    except (Unreadable, NotPossible) as reason:
        out, code = str(reason), REFUSED
    sys.stdout.buffer.write(out.encode(errors="replace"))
    sys.stdout.flush()
    sys.exit(code)


def show(suffix: str, arguments: dict[str, Any], content: bytes) -> str:
    names = names_in(content) if content.startswith(b"PK") else set()
    kind = next((kind for kind, (part, _) in KINDS.items() if part in names), None)
    if kind is None:
        raise Unreadable("Only .xlsx, .docx and .pptx files can be read with this tool.")
    if kind != suffix:
        raise Unreadable(f"It is a .{kind} file, so use the tool read_{kind}.")
    [reader] = (one for one in READERS if one.suffix == suffix)
    part = reader.model.model_validate(arguments)
    if suffix == "xlsx":
        from .workbook_details import workbook

        return workbook(content, part.sheet, part.cells, MAX_SHOWN)
    if suffix == "docx":
        return document(content, part.start)
    return deck(content, part.slide)


def size(width: int | None, height: int | None) -> str:
    return f"{centimeters(width)} x {centimeters(height)} cm"


def centimeters(length: int | None) -> str:
    return f"{(length or 0) / CENTIMETER:.1f}".removesuffix(".0")


def one_line(text: str) -> str:
    return " ".join(text.split())


# Documents


def document(content: bytes, start: int) -> str:
    text = "\n".join(document_lines(content))
    if start and start >= len(text):
        raise NotPossible(f"It ends after {len(text)} characters.")
    end = start + MAX_SHOWN
    if end >= len(text):
        return text[start:]
    return f"{text[start:end]}\n[{len(text)} characters. Read on with start {end}.]"


def document_lines(content: bytes) -> Iterator[str]:
    from docx import Document

    source = Document(BytesIO(content))
    for number, section in enumerate(source.sections, 1):
        page = size(section.page_width, section.page_height)
        margins = [section.top_margin, section.right_margin]
        margins += [section.bottom_margin, section.left_margin]
        yield (
            f"Section {number}: page {page}, margins {', '.join(map(centimeters, margins))} cm "
            "(top, right, bottom, left)"
        )
        kinds = [("Header", section.header), ("Footer", section.footer)]
        if section.different_first_page_header_footer:
            kinds += [("Header of the first page", section.first_page_header)]
            kinds += [("Footer of the first page", section.first_page_footer)]
        if source.settings.odd_and_even_pages_header_footer:
            kinds += [("Header of even pages", section.even_page_header)]
            kinds += [("Footer of even pages", section.even_page_footer)]
        for name, part in kinds:
            if part.is_linked_to_previous:
                continue
            if text := one_line(" ".join(texts_in(part._element))):
                yield f"{name}: {text}"
    yield "\nEach paragraph begins with its style:\n"
    styles = {style.style_id: style.name for style in source.styles}
    usual = {
        kind: next((one.name for one in source.styles if one.type == kind and is_default(one)), "")
        for kind in (1, 3)
    }
    yield from document_blocks(source.element.body, styles, usual)
    yield from document_notes(source)


def is_default(style: Any) -> bool:
    from .read import WORD

    return style.element.get(f"{WORD}default") in ("1", "true")


def texts_in(parent: Any) -> Iterator[str]:
    from .read import WORD, paragraph

    for one in parent.iter(f"{WORD}p"):
        yield paragraph(one)


def document_blocks(parent: Any, styles: dict, usual: dict) -> Iterator[str]:
    from .read import SKIPPED, WORD, cell_text, cells, line, paragraph

    for child in parent:
        if child.tag == f"{WORD}p":
            text = paragraph(child).strip()
            pictures = len([*child.iter("{*}blip")])
            extra = f" [{count(pictures, 'picture')}]" if pictures else ""
            if text or extra:
                style = child.find(f"{WORD}pPr/{WORD}pStyle")
                name = styles.get(style.get(f"{WORD}val")) if style is not None else usual[1]
                yield f"[{name}] {text}{extra}"
        elif child.tag == f"{WORD}tbl":
            rows = [
                row
                for row in child.iter(f"{WORD}tr")
                if next(row.iterancestors(f"{WORD}tbl")) is child
            ]
            style = child.find(f"{WORD}tblPr/{WORD}tblStyle")
            name = styles.get(style.get(f"{WORD}val")) if style is not None else usual[3]
            yield f"[Table with {count(len(rows), 'row')}, {name or 'no style'}]"
            for row in rows:
                yield line(cell_text(cell, {}) for cell in cells(row))
            yield "[End of the table]"
        elif child.tag not in SKIPPED:
            yield from document_blocks(child, styles, usual)


def document_notes(source: Any) -> Iterator[str]:
    from .package import parse
    from .read import WORD

    for relation in source.part.rels.values():
        kind = relation.reltype.rpartition("/")[2]
        if relation.is_external or kind not in ("comments", "footnotes", "endnotes"):
            continue
        tree = parse(relation.target_part.blob)
        found = []
        for one in tree.iter(f"{WORD}comment", f"{WORD}footnote", f"{WORD}endnote"):
            # Those with a type are only the lines above the notes.
            text = one_line(" ".join(texts_in(one)))
            if text and one.get(f"{WORD}type") in (None, "normal"):
                author = one.get(f"{WORD}author")
                found.append(f"- {author}: {text}" if author else f"- {text}")
        if found:
            yield f"\n{kind.capitalize()}:"
            yield from some(found)


def some(lines: list[str]) -> Iterable[str]:
    more = len(lines) - MAX_NOTES
    return [*lines[:MAX_NOTES], f"and {more} more"] if more > 0 else lines


# Decks


def deck(content: bytes, only: int | None) -> str:
    from pptx import Presentation

    source = Presentation(BytesIO(content))
    slides = list(source.slides)
    if only and only > len(slides):
        raise NotPossible(f"There is no slide {only}. It has {count(len(slides), 'slide')}.")
    out = [f"{count(len(slides), 'slide')}, {size(source.slide_width, source.slide_height)}"]
    left = MAX_SHOWN - len(out[0])
    for number, slide in enumerate(slides, 1):
        if only and number != only:
            continue
        text = "\n".join(slide_lines(number, slide))
        if len(text) >= left:
            if len(out) == 1:
                out.append(text[:left] + "\n[The rest of this slide is missing.]")
                number += 1
            if not only and number <= len(slides):
                out.append(f"[Slides from {number} on are missing. Read them one by one.]")
            break
        left -= len(text) + 1
        out.append(text)
    return "\n".join(out)


def slide_lines(number: int, slide: Any) -> Iterator[str]:
    hidden = ", hidden" if slide._element.get("show") in ("0", "false") else ""
    yield f'\n## Slide {number}, layout "{slide.slide_layout.name}"{hidden}\n'
    for shape in slide.shapes:
        yield from shape_lines(shape, "")
    if slide.has_notes_slide and (notes := slide.notes_slide.notes_text_frame):
        text = notes.text.strip()
        if text:
            yield f"Notes: {text}"


def shape_lines(shape: Any, indent: str) -> Iterator[str]:
    from .read import shape_text

    kind = "shape"
    if shape.is_placeholder:
        kind = f"placeholder {shape.placeholder_format.type}".partition(" (")[0].lower()
    elif hasattr(shape, "shapes"):
        kind = "group"
    elif getattr(shape, "has_chart", False):
        kind = "chart"
    elif getattr(shape, "has_table", False):
        kind = "table"
    elif shape._element.tag.endswith("}pic"):
        kind = "picture"
    place = f"{centimeters(shape.left)}, {centimeters(shape.top)}"
    yield f'{indent}- {kind} "{shape.name}" at {place}, {size(shape.width, shape.height)}'
    if hasattr(shape, "shapes"):
        for inner in shape.shapes:
            yield from shape_lines(inner, indent + "  ")
        return
    for text in shape_text(shape):
        for line in text.strip("\n").split("\n"):
            if line.strip():
                yield f"{indent}  {line}"


if __name__ == "__main__":
    main()
