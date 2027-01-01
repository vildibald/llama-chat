"""Moves the references to cells in formulas when rows are added or deleted."""

import re
from dataclasses import dataclass

from openpyxl.formula import Tokenizer

from .matching import NotPossible

MAX_ROW = 1_048_576
CELLS = re.compile(r"(\$?[A-Z]{1,3})?(\$?)(\d+)(?::(\$?[A-Z]{1,3})?(\$?)(\d+))?", re.I)
# Without quotes. Others have them.
PLAIN = re.compile(r"[^\W\d][\w.]*")
CELL_LIKE = re.compile(r"[A-Z]{1,3}\d+|R\d*C\d*", re.I)
LOST = "#REF!"


@dataclass(frozen=True)
class Move:
    """Adds `count` rows after the row `after`, or deletes them if `count` is negative."""

    sheet: str
    after: int
    count: int

    def row(self, row: int) -> int | None:
        """Where a row is now."""
        if row <= self.after:
            return row
        if self.count < 0 and row <= self.after - self.count:
            return None
        return row + self.count

    def rows(self, first: int, last: int, grows: bool) -> tuple[int, int] | None:
        """Where several rows are now. They grow when rows are added in them, and with `grows` also
        when they are added right below."""
        if first > last:
            first, last = last, first
        if self.count > 0:
            at_end = grows and first < last == self.after
            new_last = last + self.count if last > self.after or at_end else last
            return (first if first <= self.after else first + self.count), min(new_last, MAX_ROW)
        gone = self.after - self.count
        new_first = self.row(first) or self.after + 1
        new_last = self.row(last) or self.after
        if first > self.after and last <= gone:
            return None
        return new_first, new_last

    def cells(self, reference: str, grows: bool) -> str | None:
        """For `B2`, `$B$2:C9` and `2:9`. None if all of it is gone. Others stay as they are."""
        match = CELLS.fullmatch(reference)
        if not match:
            return reference
        column, fixed, first, end_column, end_fixed, last = match.groups()
        if last is None:
            if column is None:
                return reference
            row = self.row(int(first))
            return None if row is None else f"{column}{fixed}{row}"
        rows = self.rows(int(first), int(last), grows)
        if rows is None:
            return None
        return f"{column or ''}{fixed}{rows[0]}:{end_column or ''}{end_fixed}{rows[1]}"

    def areas(self, references: str, grows: bool) -> str:
        """For attributes that have several, with spaces between them."""
        moved = (self.cells(one, grows) for one in references.split())
        return " ".join(one for one in moved if one)

    def formula(self, formula: str, sheet: str | None, row: int | None = None) -> str:
        """`sheet` and `row` are where the formula is."""

        if "!" not in formula and (sheet is None or sheet.lower() != self.sheet.lower()):
            return formula

        def move(token: str) -> str:
            prefix, mark, cells = token.rpartition("!")
            name = unquoted(prefix) if mark else sheet
            if name is not None and ":" in name and "[" not in name:
                raise NotPossible(
                    f"The formula ={formula} refers to several sheets at once, so rows cannot be "
                    "added or deleted."
                )
            if name is None or name.lower() != self.sheet.lower():
                return token
            # A part of a longer reference, such as INDEX(…):B5.
            start = ":" if cells.startswith(":") else ""
            cells = cells.removeprefix(":")
            match = CELLS.fullmatch(cells)
            # A sum up to its own row, which goes on counting in each row.
            runs = (
                match is not None
                and match[6] is not None
                and row is not None
                and name == sheet
                and int(match[3]) <= row <= int(match[6])
            )
            moved = self.cells(cells, grows=not runs)
            return f"{prefix}{mark}{start}{LOST if moved is None else moved}"

        return each_reference(formula, move)


def each_reference(formula: str, change) -> str:
    """`formula` has no = at the beginning."""
    if not re.search(r"\d|!", formula):
        return formula
    items = Tokenizer(f"={formula}").items
    return "".join(
        change(item.value) if (item.type, item.subtype) == ("OPERAND", "RANGE") else item.value
        for item in items
    )


def sheets_in(formula: str) -> set[str]:
    """The names of the sheets that a formula refers to, in small letters."""
    found: set[str] = set()
    if "!" not in formula:
        return found

    def note(token: str) -> str:
        prefix, mark, _ = token.rpartition("!")
        if mark:
            name = unquoted(prefix)
            found.update([name.lower()] if "[" in name else name.lower().split(":"))
        return token

    each_reference(formula, note)
    return found


def renamed(formula: str, old: str, new: str) -> str:
    def rename(token: str) -> str:
        prefix, mark, cells = token.rpartition("!")
        name = unquoted(prefix)
        if not mark or "[" in name:
            return token
        names = name.split(":")
        if old.lower() not in [one.lower() for one in names]:
            return token
        return quoted(":".join(new if one.lower() == old.lower() else one for one in names)) + (
            f"!{cells}"
        )

    return each_reference(formula, rename)


def unquoted(name: str) -> str:
    if name.startswith("'") and name.endswith("'") and len(name) > 1:
        return name[1:-1].replace("''", "'")
    return name


def quoted(name: str) -> str:
    is_plain = all(PLAIN.fullmatch(one) and not CELL_LIKE.fullmatch(one) for one in name.split(":"))
    return name if is_plain else "'" + name.replace("'", "''") + "'"
