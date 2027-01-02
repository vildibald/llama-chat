"""The tools that change a file and keep everything else in it.

Like `read`, they open files that users get from anywhere, so each one is changed in a process of
its own, with limits: `python -m chat_docs.edit` takes one line of JSON and the file from stdin,
and writes the outline as one line of JSON and the new file to stdout.
"""

import base64
import binascii
import json
import logging
import sys
import warnings
import zipfile
from dataclasses import dataclass
from io import BytesIO
from typing import Any

from pydantic import BaseModel, ValidationError

from . import changes
from .matching import NotPossible
from .read import REFUSED, Unreadable, isolated, limit, names_in
from .tools import OFFICE, File, Refused, explain, file_name, unpack, without

# The main part of each kind of file, and its type without macros.
KINDS = {
    "xlsx": ("xl/workbook.xml", "spreadsheetml.sheet"),
    "docx": ("word/document.xml", "wordprocessingml.document"),
    "pptx": ("ppt/presentation.xml", "presentationml.presentation"),
}
MAX_LINES = 60

EXAMPLES: dict[str, list[dict[str, Any]]] = {
    "xlsx": [
        {"type": "set_cells", "sheet": "May", "cells": [{"cell": "B2", "value": 4}]},
        {
            "type": "add_rows",
            "sheet": "May",
            "after_row": 3,
            "new_rows": [["Chair", 2, 80, "=B{row}*C{row}"]],
        },
    ],
    "docx": [
        {"type": "replace_text", "find": "nine", "replace": "ten", "everywhere": False},
        {
            "type": "insert_blocks",
            "after": "We meet at",
            "blocks": [{"type": "paragraph", "text": "Bring your **badge**."}],
        },
        {"type": "add_table_rows", "after_row": "Eva | 12", "rows": [["Ján", "14"]]},
    ],
    "pptx": [
        {"type": "replace_text", "only_slide": None, "find": "May", "replace": "June"},
        {"type": "set_items", "slide": 2, "old_text": "Tour", "items": ["Tour", "Lunch", "Talk"]},
        {
            "type": "add_slide",
            "after_slide": 2,
            "new_slide": {"type": "bullets", "title": "Costs", "items": ["Bus", "Food"]},
        },
    ],
}


@dataclass(frozen=True)
class Editor:
    suffix: str
    description: str
    model: type[BaseModel]

    @property
    def name(self) -> str:
        return f"edit_{self.suffix}"

    def example(self) -> str:
        """Without the file, for which a client can have another form."""
        return json.dumps({"edits": EXAMPLES[self.suffix]}, ensure_ascii=False)

    def schema(self) -> dict[str, Any]:
        return with_file(self.model)


def with_file(model: type[BaseModel]) -> dict[str, Any]:
    """The schema of a tool that takes a file."""
    schema = model.model_json_schema()
    without(schema, "discriminator")
    file = {
        "type": "object",
        "required": ["name", "content"],
        "properties": {
            "name": {"type": "string"},
            "content": {"type": "string", "description": "The file in base64"},
        },
    }
    schema["properties"] = {"file": file} | schema["properties"]
    schema["required"] = ["file", *schema.get("required", [])]
    return schema


KEEPS = " Everything else in it stays as it is, and the user gets a new file."
EDITORS = [
    Editor(
        "xlsx",
        "Changes an Excel workbook that is there already: cells, rows and sheets." + KEEPS,
        changes.WorkbookChanges,
    ),
    Editor(
        "docx",
        "Changes a Word document that is there already: texts, paragraphs, lists and tables."
        + KEEPS,
        changes.DocumentChanges,
    ),
    Editor(
        "pptx",
        "Changes a PowerPoint presentation that is there already: texts, tables, charts, notes and "
        "slides." + KEEPS,
        changes.DeckChanges,
    ),
]


def run(editor: Editor, arguments: dict[str, Any]) -> File:
    arguments = dict(arguments)
    name, content = the_file(arguments.pop("file", None))
    arguments = unpack(arguments)
    try:
        wanted = editor.model.model_validate(arguments)
    except ValidationError as error:
        raise Refused(
            f"{explain(error)}\nThe form of right arguments, besides file: {editor.example()}"
        ) from None
    order = json.dumps({"suffix": editor.suffix, "arguments": arguments}).encode()
    try:
        out = isolated("chat_docs.edit", order + b"\n" + content)
    except Unreadable as reason:
        raise Refused(f"No file was made, and no edit was done. {reason}") from None
    first, _, changed = out.partition(b"\n")
    stem = name.rsplit("/")[-1].rsplit("\\")[-1].rpartition(".")
    stem = (wanted.new_name or "").strip().removesuffix(f".{editor.suffix}") or stem[0] or stem[2]
    name = f"{file_name(stem)}.{editor.suffix}"
    lines = json.loads(first)
    if len(lines) > MAX_LINES:
        lines = [*lines[:MAX_LINES], f"and {len(lines) - MAX_LINES} more changes"]
    outline = "\n".join([f"Changed {name}:", *lines])
    return File(name, OFFICE + KINDS[editor.suffix][1], changed, outline)


def the_file(file: Any) -> tuple[str, bytes]:
    try:
        name, content = file["name"], file["content"]
        return str(name), base64.b64decode(content, validate=True)
    except (KeyError, TypeError, ValueError, binascii.Error):
        raise Refused("file needs a name and the content in base64.") from None


def main() -> None:
    limit()
    # Only the last line of stderr counts, which is that of an error.
    warnings.simplefilter("ignore")
    logging.disable()
    order, _, content = sys.stdin.buffer.read().partition(b"\n")
    try:
        order = json.loads(order)
        lines, changed = change(order["suffix"], order["arguments"], content)
    except (Unreadable, NotPossible) as reason:
        out, code = str(reason).encode(errors="replace"), REFUSED
    else:
        out, code = json.dumps(lines).encode() + b"\n" + changed, 0
    sys.stdout.buffer.write(out)
    sys.stdout.flush()
    sys.exit(code)


def change(suffix: str, arguments: dict[str, Any], content: bytes) -> tuple[list[str], bytes]:
    check(suffix, content)
    if suffix == "xlsx":
        from .edit_workbook import edit
    elif suffix == "docx":
        from .edit_document import edit
    else:
        from .edit_deck import edit
    [editor] = (editor for editor in EDITORS if editor.suffix == suffix)
    return edit(content, editor.model.model_validate(arguments).edits)


def check(suffix: str, content: bytes) -> None:
    """Refuses what would come back broken."""
    if not content.startswith(b"PK"):
        raise Unreadable("Only .xlsx, .docx and .pptx files can be changed.")
    names = names_in(content)
    kind = next((kind for kind, (part, _) in KINDS.items() if part in names), None)
    if kind is None:
        raise Unreadable("Only .xlsx, .docx and .pptx files can be changed.")
    if kind != suffix:
        raise Unreadable(f"It is a .{kind} file, so use the tool edit_{kind}.")
    if any("vbaProject" in name for name in names):
        raise Unreadable("It has macros. Files with macros cannot be changed.")
    with zipfile.ZipFile(BytesIO(content)) as archive:
        types = archive.read("[Content_Types].xml") if "[Content_Types].xml" in names else b""
    # Templates and shows have the same parts, but programs want another name for them.
    if f"{KINDS[suffix][1]}.main+xml".encode() not in types:
        raise Unreadable(f"It is no normal .{suffix} file. Save it as one first.")
    if any(name.startswith("_xmlsignatures/") for name in names):
        raise Unreadable("It has a digital signature, which a change would break.")


if __name__ == "__main__":
    main()
