"""Finds and replaces texts in documents and slides, without a change of their look."""

import re
from collections.abc import Callable, Iterable
from typing import Any

# One letter for one letter, so that places stay the same. Models do not see the difference.
ALIKE = str.maketrans("\xa0\u202f\u2007‘’‚“”„‑–—", "   '''\"\"\"---")
MARK = re.compile(r"^(#{1,6}|-)\s+")
# As much of a text as the model needs to recognize it.
SHOWN = 80


class NotPossible(Exception):
    """An edit cannot be done. The text is for the model."""


def alike(text: str) -> str:
    return text.translate(ALIKE)


def normal(text: str) -> str:
    """One line, without the marks that `read` puts before headings and items."""
    return MARK.sub("", " ".join(alike(text).split()))


def quote(text: str) -> str:
    line = " ".join(text.split())
    return repr(line if len(line) <= SHOWN else line[: SHOWN - 1] + "…")


def find_one(wanted: str, all: Iterable[tuple[str, Any]], what: str) -> Any:
    """The one whose text is the wanted one, or else begins with it."""
    wanted = normal(wanted)
    if not wanted:
        raise NotPossible(f"The text of a {what} is empty.")
    texts = [(normal(text), found) for text, found in all]
    for fits in (str.__eq__, str.startswith):
        found = [found for text, found in texts if fits(text, wanted)]
        if len(found) == 1:
            return found[0]
        if found:
            raise NotPossible(
                f"{len(found)} {what}s are or begin with {quote(wanted)}. Use more of the text, or "
                "another place that is there only once."
            )
    raise NotPossible(
        f"No {what} is or begins with {quote(wanted)}. Copy the text exactly from the file."
    )


# A text and the element that has it, or None for what is no text, such as a line break.
Piece = tuple[Any, str]


def places(pieces: list[Piece], find: str) -> list[int]:
    text, find, out = alike("".join(text for _, text in pieces)), alike(find), []
    at = text.find(find)
    while at >= 0:
        out.append(at)
        at = text.find(find, at + len(find))
    return out


def swap(pieces: list[Piece], find: str, new: str, write: Callable[[Any, str], None]) -> int:
    """Replaces a text that can begin in one piece and end in another. The first one gets the new
    text, and so its look."""
    found = places(pieces, find)
    for start in reversed(found):
        end, at, is_written = start + len(find), 0, False
        for number, (element, text) in enumerate(pieces):
            first, last = max(start - at, 0), min(end - at, len(text))
            # With the old length.
            at += len(text)
            if first >= last:
                continue
            if element is None:
                raise NotPossible(
                    f"{quote(find)} goes over a line break or a tab. Replace the parts one by one."
                )
            text = text[:first] + ("" if is_written else new) + text[last:]
            is_written = True
            pieces[number] = (element, text)
            write(element, text)
    return len(found)
