"""The tools, without the protocol: from the arguments to a file and its outline."""

import json
import re
import unicodedata
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from pydantic import BaseModel, ValidationError

from . import deck, document, model, workbook

OFFICE = "application/vnd.openxmlformats-officedocument."
MAX_PROBLEMS = 10

# Small models leave out fields until they see them in an example.
EXAMPLES = {
    "create_xlsx": {
        "title": "Orders",
        "sheets": [
            {
                "name": "May",
                "columns": [
                    {"header": "Product", "format": "text"},
                    {"header": "Pieces", "format": "integer"},
                    {"header": "Price", "format": "currency", "currency": "EUR"},
                    {"header": "Total", "format": "currency", "currency": "EUR"},
                ],
                "rows": [["Lamp", 3, 19.9, "=B2*C2"], ["Desk", 1, 250, "=B3*C3"]],
                "totals": ["Total"],
                "chart": {
                    "title": "Sales",
                    "kind": "column",
                    "categories": "Product",
                    "series": ["Total"],
                },
            }
        ],
    },
    "create_docx": {
        "title": "Visit",
        "blocks": [
            {"type": "heading_1", "text": "Plan"},
            {"type": "paragraph", "text": "We meet at **nine**."},
            {"type": "bullets", "items": ["Tour", "Lunch"]},
            {"type": "numbered", "items": ["Register", "Get a badge"]},
            {"type": "heading_2", "text": "Rooms", "new_page": True},
            {"type": "table", "header": ["Who", "Room"], "rows": [["Eva", "12"]]},
        ],
    },
    "create_pptx": {
        "title": "Visit",
        "slides": [
            {"type": "title", "title": "Our visit", "subtitle": "May"},
            {"type": "bullets", "title": "Plan", "items": ["Tour", "Lunch"]},
            {
                "type": "chart",
                "title": "Guests",
                "kind": "column",
                "categories": ["2025", "2026"],
                "series": [{"name": "Guests", "values": [5, 8]}],
            },
        ],
    },
}


@dataclass(frozen=True)
class Tool:
    name: str
    description: str
    model: type[BaseModel]
    render: Callable[[Any], bytes]
    outline: Callable[[Any], list[str]]
    suffix: str
    mime: str

    def example(self) -> str:
        return json.dumps(EXAMPLES[self.name])

    def schema(self) -> dict[str, Any]:
        schema = self.model.model_json_schema()
        # Its references would point to nothing after a client has filled in the definitions.
        without(schema, "discriminator")
        return schema


@dataclass(frozen=True)
class File:
    name: str
    mime: str
    content: bytes
    outline: str


class Refused(Exception):
    """The arguments are wrong. The text is for the model."""


def make_tools(templates: Path | None = None) -> list[Tool]:
    """Raises ValueError when a template cannot be used."""
    word = find(templates, "document.docx", document)
    slides = find(templates, "deck.pptx", deck)
    again = " It always makes a new file with the whole content."
    return [
        Tool(
            "create_xlsx",
            "Makes an Excel workbook from tables, with formulas, sums and charts." + again,
            model.Workbook,
            workbook.render,
            workbook.outline,
            "xlsx",
            OFFICE + "spreadsheetml.sheet",
        ),
        Tool(
            "create_docx",
            "Makes a Word document from headings, paragraphs, lists and tables." + again,
            model.Document,
            lambda source: document.render(source, word),
            document.outline,
            "docx",
            OFFICE + "wordprocessingml.document",
        ),
        Tool(
            "create_pptx",
            "Makes a PowerPoint presentation from slides with bullets, columns, tables or charts."
            + again,
            model.Deck,
            lambda source: deck.render(source, slides),
            deck.outline,
            "pptx",
            OFFICE + "presentationml.presentation",
        ),
    ]


def find(folder: Path | None, name: str, module) -> Path | None:
    path = folder / name if folder else None
    if path is None or not path.exists():
        return None
    try:
        problems = module.problems(module.load(path))
    except Exception as error:
        raise ValueError(f"{path} cannot be opened: {error}") from error
    if problems:
        raise ValueError(f"{path} cannot be used: {'; '.join(problems)}")
    return path


def run(tool: Tool, arguments: dict[str, Any]) -> File:
    try:
        source = tool.model.model_validate(unpack(arguments))
    except ValidationError as error:
        raise Refused(f"{explain(error)}\nThe form of right arguments: {tool.example()}") from None
    content = tool.render(source)
    name = f"{file_name(source.title)}.{tool.suffix}"
    outline = "\n".join([f"Made {name}:", *tool.outline(source)])
    return File(name, tool.mime, content, outline)


def unpack(arguments: dict[str, Any]) -> dict[str, Any]:
    """Small models often write the long list as a text that contains it."""

    def one(value: Any) -> Any:
        if isinstance(value, str) and value.lstrip().startswith("["):
            try:
                return json.loads(value)
            except ValueError:
                pass
        return value

    lists = ("sheets", "blocks", "slides", "edits")
    return {key: one(value) if key in lists else value for key, value in arguments.items()}


def explain(error: ValidationError) -> str:
    problems = error.errors(include_url=False, include_context=False, include_input=False)
    lines = ["No file was made. Correct this and call the tool again:"]
    for problem in problems[:MAX_PROBLEMS]:
        place = ""
        for depth, part in enumerate(problem["loc"]):
            # The library names the kinds of blocks and cells, which means nothing to the model.
            before = ("", "", *problem["loc"][:depth])[-2:]
            kind = before[0] in ("blocks", "slides", "edits") or before[1] == "new_slide"
            if kind or (isinstance(part, str) and not part.isidentifier()) or part == "float":
                continue
            place += f"[{part}]" if isinstance(part, int) else f".{part}"
        message = problem["msg"].removeprefix("Value error, ")
        if problem["type"] == "union_tag_not_found":
            message = "The field 'type' is missing"
        lines.append(f"- {place.lstrip('.') or 'arguments'}: {message}")
    if len(problems) > MAX_PROBLEMS:
        lines.append(f"- and {len(problems) - MAX_PROBLEMS} more")
    return "\n".join(lines)


def file_name(title: str) -> str:
    title = unicodedata.normalize("NFC", title)
    name = " ".join(re.sub(r"[^\w\s.,()&+-]", " ", title).split())
    return name[:80].strip(" .") or "file"


def without(schema: Any, key: str) -> None:
    if isinstance(schema, dict):
        schema.pop(key, None)
    for value in schema.values() if isinstance(schema, dict) else schema:
        if isinstance(value, dict | list):
            without(value, key)
