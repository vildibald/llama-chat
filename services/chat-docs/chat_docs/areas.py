"""Cells that have something in common, such as a number format, as areas like B2:D32."""

from collections.abc import Hashable
from typing import Any

from openpyxl.utils import get_column_letter


class Areas:
    """The cells have to come row by row."""

    def __init__(self) -> None:
        # The columns of the areas that are done, by their rows and what they have.
        self.done: dict[tuple[int, int, Hashable], list[int]] = {}
        # For each column, the first and the last row of the area that can still grow.
        self.open: dict[int, tuple[int, int, Hashable]] = {}
        self.whole: list[tuple[int, int, Hashable]] = []

    def add_columns(self, first: int, last: int, what: Hashable) -> None:
        """For whole columns, whose cells then need no area of their own."""
        self.whole.append((first, last, what))

    def add(self, column: int, row: int, what: Hashable) -> None:
        if any(first <= column <= last and what == one for first, last, one in self.whole):
            return
        before = self.open.get(column)
        if before and before[1] == row - 1 and before[2] == what:
            self.open[column] = (before[0], row, what)
            return
        self.close(column)
        self.open[column] = (row, row, what)

    def close(self, column: int) -> None:
        if found := self.open.pop(column, None):
            self.done.setdefault(found, []).append(column)

    def all(self) -> list[tuple[Any, list[str]]]:
        """Each thing with its areas, from the top left."""
        for column in sorted(self.open):
            self.close(column)
        found = [
            (0, first, what, columns(first, last))
            for first, last, what in sorted(self.whole, key=lambda one: one[:2])
        ]
        for (upper, lower, what), members in self.done.items():
            for first, last in joined(members):
                start = f"{get_column_letter(first)}{upper}"
                end = f"{get_column_letter(last)}{lower}"
                found.append((upper, first, what, start if start == end else f"{start}:{end}"))
        out: dict[Any, list[str]] = {}
        for _, _, what, area in sorted(found, key=lambda one: one[:2]):
            out.setdefault(what, []).append(area)
        return list(out.items())

    def summary(self, limit: int) -> str:
        """In one line, with at most so many areas."""
        parts, left, more = [], limit, 0
        for what, areas in self.all():
            shown = areas[:left]
            left -= len(shown)
            more += len(areas) - len(shown)
            if shown:
                text = " ".join(str(what).split())
                parts.append(f"{', '.join(shown)} {text[:100]}".rstrip())
        if more:
            parts.append(f"and {more} more")
        return "; ".join(parts)


def columns(first: int, last: int) -> str:
    return f"{get_column_letter(first)}:{get_column_letter(last)}"


def joined(numbers: list[int]) -> list[tuple[int, int]]:
    """Those that follow each other, as the first and the last one."""
    out: list[tuple[int, int]] = []
    for number in sorted(numbers):
        if out and out[-1][1] == number - 1:
            out[-1] = (out[-1][0], number)
        else:
            out.append((number, number))
    return out
