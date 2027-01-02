"""Changes an Excel workbook in place.

Libraries that read a workbook and write it again lose what they do not know, such as shapes,
sparklines and the details of charts. So this only changes the XML of what an edit is about.
"""

import re
from collections.abc import Iterator
from copy import deepcopy
from datetime import date
from typing import Any

from lxml import etree
from openpyxl.formula.translate import Translator
from openpyxl.utils import column_index_from_string, get_column_letter
from openpyxl.utils.datetime import CALENDAR_MAC_1904, CALENDAR_WINDOWS_1900, to_excel
from xlsxwriter.worksheet import Worksheet

from . import workbook as making
from .changes import (
    MAX_ROW,
    ROW,
    AddRows,
    AddSheet,
    DeleteRows,
    DeleteSheet,
    RenameSheet,
    SetCells,
)
from .matching import NotPossible, quote
from .model import Workbook
from .package import LINKS, Package
from .references import Move, renamed, sheets_in
from .styles import Styles, join_styles
from .text import count
from .times import DAY, moment, parse, show

M = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"
R = f"{{{LINKS}}}"
XM = "{http://schemas.microsoft.com/office/excel/2006/main}"
XDR = "{http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing}"
VML = "{urn:schemas-microsoft-com:office:excel}"
SPACE = "{http://www.w3.org/XML/1998/namespace}space"
BOOK = "xl/workbook.xml"
NUMBER = re.compile(r"-?\d+(\.\d+)?")
# Stands for the number of a new row in its formula. Larger sheets are refused.
ITSELF = 900_000
MAX_SHOWN = 20
MAX_COLUMN = 16_384
WRITER = Worksheet()
OTHER_FILE = re.compile(r"(^|[^\w\[\]:,])\[\d+\]")


def edit(content: bytes, edits: list[Any]) -> tuple[list[str], bytes]:
    book = Book(content)
    lines = [""] * len(edits)
    for at, change in in_order(edits):
        try:
            lines[at] = f"- {book.apply(change)}"
        except NotPossible as reason:
            raise NotPossible(f"Edit {at + 1} ({change.type}): {reason}") from None
    book.finish()
    lines += [f"- {note}" for note in book.notes()]
    return lines, book.package.save()


def in_order(edits: list[Any]) -> list[tuple[int, Any]]:
    """So that each edit finds its rows and sheets where they are in the original."""
    check_rows(edits)
    kinds = [SetCells, AddSheet, (AddRows, DeleteRows), DeleteSheet, RenameSheet]

    def key(one: tuple[int, Any]) -> tuple[int, int, bool]:
        change = one[1]
        kind = next(at for at, kind in enumerate(kinds) if isinstance(change, kind))
        # From the bottom up, so that the rows above keep their numbers.
        row = getattr(change, "after_row", None) or getattr(change, "first_row", 1) - 1
        # New rows after those that go, which would otherwise be the wrong ones.
        return kind, -row, isinstance(change, AddRows)

    return sorted(enumerate(edits), key=key)


def check_rows(edits: list[Any]) -> None:
    for number, change in enumerate(edits, 1):
        for other in edits[: number - 1]:
            if problem := clash(change, other) or clash(other, change):
                raise NotPossible(f"Edit {number} ({change.type}): {problem}")


def clash(one: Any, other: Any) -> str | None:
    if isinstance(one, DeleteSheet):
        name = getattr(other, "sheet", getattr(other, "deleted_sheet", None))
        if name and name.lower() == one.deleted_sheet.lower():
            return "Another edit is about the same sheet, which is deleted."
        return None
    if isinstance(one, RenameSheet) and isinstance(other, RenameSheet):
        return "It is renamed twice." if one.sheet.lower() == other.sheet.lower() else None
    if getattr(one, "sheet", "").lower() != getattr(other, "sheet", "-").lower():
        return None
    match one, other:
        case AddRows(), AddRows() if one.after_row == other.after_row:
            return "Another edit adds rows at the same place. Add them together."
        case DeleteRows(), DeleteRows() if (
            one.first_row <= other.last_row and other.first_row <= one.last_row
        ):
            return "Another edit deletes the same rows."
        case DeleteRows(), AddRows() if one.first_row <= other.after_row <= one.last_row:
            return f"Row {other.after_row} is deleted. Add the rows after one that stays."
        case DeleteRows(), SetCells():
            for cell in other.cells:
                if one.first_row <= split(cell.cell)[1] <= one.last_row:
                    return f"{cell.cell} is in a row that is deleted."
    return None


def split(cell: str) -> tuple[int, int]:
    """The column and the row, both from 1."""
    match = re.fullmatch(r"([A-Z]+)(\d+)", cell.upper())
    if match is None:
        raise NotPossible(f"{cell!r} is not a cell.")
    column = column_index_from_string(match[1])
    if column > MAX_COLUMN:
        raise NotPossible(f"There is no column {match[1]}.")
    return column, int(match[2])


def corners(area: str) -> tuple[int, int, int, int]:
    """The first column and row, and the last ones."""
    first, _, last = area.replace("$", "").partition(":")
    return *split(first), *split(last or first)


def is_in(column: int, row: int, area: str) -> bool:
    left, upper, right, lower = corners(area)
    return left <= column <= right and upper <= row <= lower


class Book:
    def __init__(self, content: bytes) -> None:
        self.package = Package(content)
        self.root = self.package.tree(BOOK)
        if self.root.tag != f"{M}workbook":
            raise NotPossible("It is in the strict format. Save it as a normal .xlsx file first.")
        self.targets = {
            one.get("Id"): (kind, target) for one, kind, target in self.package.relations(BOOK)
        }
        self.styles = Styles(self.package.tree(self.part_of_kind("styles")))
        self.strings: list[str] | None = None
        self.has_ready: set[str] = set()
        properties = self.root.find(f"{M}workbookPr")
        is_mac = properties is not None and properties.get("date1904") in ("1", "true")
        self.epoch = CALENDAR_MAC_1904 if is_mac else CALENDAR_WINDOWS_1900

    def part_of_kind(self, kind: str) -> str:
        found = [target for one, target in self.targets.values() if one == kind]
        if not found or found[0] not in self.package.parts:
            raise NotPossible(f"The workbook has no {kind}, so it cannot be changed.")
        return found[0]

    # Sheets

    def entries(self) -> list[Any]:
        return list(self.root.find(f"{M}sheets"))

    def names(self) -> list[str]:
        return [entry.get("name") for entry in self.entries()]

    def find(self, name: str) -> Any:
        for entry in self.entries():
            if entry.get("name").lower() == name.lower():
                return entry
        raise NotPossible(
            f"There is no sheet {name!r}. The sheets are: {', '.join(map(repr, self.names()))}."
        )

    def part(self, entry: Any) -> str:
        return self.targets[entry.get(f"{R}id")][1]

    def worksheets(self) -> Iterator[tuple[str, str]]:
        """The names and parts of all sheets with cells."""
        for entry in self.entries():
            kind, target = self.targets.get(entry.get(f"{R}id"), ("", ""))
            if kind == "worksheet" and target in self.package.parts:
                yield entry.get("name"), target

    def sheet(self, name: str) -> "Cells":
        entry = self.find(name)
        name = entry.get("name")
        part = dict(self.worksheets()).get(name)
        if part is None:
            raise NotPossible(f"The sheet {name!r} has no cells.")
        return self.cells_of(name, part)

    def cells_of(self, name: str, part: str) -> "Cells":
        cells = Cells(self, name, part)
        if part not in self.has_ready:
            cells.make_ready()
            self.has_ready.add(part)
        return cells

    def apply(self, change: Any) -> str:
        match change:
            case SetCells():
                return self.set_cells(change)
            case AddRows():
                return self.add_rows(change)
            case DeleteRows():
                return self.delete_rows(change)
            case AddSheet():
                return self.add_sheet(change)
            case RenameSheet():
                return self.rename(change)
            case DeleteSheet():
                return self.delete_sheet(change)
        raise TypeError(change)

    # Cells

    def set_cells(self, change: SetCells) -> str:
        sheet = self.sheet(change.sheet)
        sheet.check_headers([one.cell for one in change.cells])
        lines = []
        for one in change.cells:
            column, row = split(one.cell)
            if row > MAX_ROW:
                raise NotPossible(f"There is no row {row}.")
            old = sheet.shown(column, row)
            style = None
            if one.like:
                like = sheet.cell(*split(one.like))
                style = 0 if like is None else int(like.get("s", 0))
            sheet.set(column, row, one.value, style)
            lines.append(f"{one.cell}: {old} → {sheet.shown(column, row)}")
        more = len(lines) - MAX_SHOWN
        shown = "; ".join(lines[:MAX_SHOWN]) + (f"; and {more} more" if more > 0 else "")
        return f"Sheet {sheet.name!r}: {shown}"

    def add_rows(self, change: AddRows) -> str:
        sheet = self.sheet(change.sheet)
        last = sheet.last_row()
        if change.after_row > last:
            raise NotPossible(f"The sheet ends in row {last}.")
        new = len(change.new_rows)
        if last + new >= ITSELF:
            raise NotPossible("The sheet has no room for so many rows.")
        move = Move(sheet.name, change.after_row, new)
        look = sheet.look_for(change.after_row)
        self.move(sheet, move)
        for at, values in enumerate(change.new_rows):
            row = change.after_row + 1 + at
            sheet.copy_look(look, row)
            for column, value in enumerate(values, 1):
                if value is None or value == "":
                    continue
                if isinstance(value, str) and value.startswith("="):
                    text = move.formula(
                        value[1:].replace(ROW, str(ITSELF)), sheet.name, change.after_row
                    )
                    value = "=" + text.replace(str(ITSELF + new), str(row))
                sheet.set(column, row, value, None, is_new=True)
        first = change.after_row + 1
        where = f"row {first}" if new == 1 else f"rows {first} to {first + new - 1}"
        return f"Sheet {sheet.name!r}: {count(new, 'new row')}, now {where}"

    def delete_rows(self, change: DeleteRows) -> str:
        sheet = self.sheet(change.sheet)
        last = min(change.last_row, sheet.last_row())
        if change.first_row > last:
            raise NotPossible(f"The sheet ends in row {sheet.last_row()}.")
        sheet.check_deletion(change.first_row, last)
        self.spell_out()
        rows = sheet.rows()
        for number in range(change.first_row, last + 1):
            if number in rows:
                sheet.data.remove(rows[number])
        before = self.broken()
        self.move(sheet, Move(sheet.name, change.first_row - 1, change.first_row - 1 - last))
        broken = self.broken() - before
        note = f". {count(broken, 'reference')} to them: #REF! now" if broken else ""
        where = f"row {last}" if last == change.first_row else f"rows {change.first_row} to {last}"
        return f"Sheet {sheet.name!r}: {where} deleted{note}"

    def broken(self) -> int:
        return sum("#REF!" in (get(one) or "") for one, _, _ in self.formulas())

    def move(self, sheet: "Cells", move: Move) -> None:
        sheet.check_move(move)
        self.spell_out()
        for one, name, row in list(self.formulas()):
            formula = get(one)
            if formula:
                put(one, move.formula(formula, name, row))
        sheet.move(move)
        for part in self.package.parts:
            if part.startswith("xl/pivotCache/pivotCacheDefinition"):
                for source in self.package.tree(part).iter(f"{M}worksheetSource"):
                    if (source.get("sheet") or "").lower() == sheet.name.lower():
                        source.set("ref", move.cells(source.get("ref", ""), True) or "#REF!")

    def spell_out(self) -> None:
        for name, part in self.worksheets():
            self.cells_of(name, part).spell_out()

    def formulas(self) -> Iterator[tuple[Any, str | None, int | None]]:
        """Everything that refers to cells: an element or its attribute, and the sheet and the row
        where it is."""
        for name in self.root.iter(f"{M}definedName"):
            yield name, None, None
        for name, part in self.worksheets():
            tree = self.package.tree(part)
            for row in tree.find(f"{M}sheetData"):
                for cell in row:
                    formula = cell.find(f"{M}f")
                    if formula is not None and formula.text:
                        yield formula, name, int(row.get("r", 0))
            tags = [f"{M}formula", f"{M}formula1", f"{M}formula2", f"{XM}f"]
            for one in tree.iter(*tags):
                yield one, name, None
            for one in tree.iter(f"{M}cfvo"):
                if one.get("type") == "formula" and one.get("val"):
                    yield (one, "val"), name, None
            for one in tree.iter(f"{M}hyperlink"):
                if "!" in (one.get("location") or ""):
                    yield (one, "location"), name, None
            for _, kind, target in self.package.relations(part):
                if kind == "table" and target in self.package.parts:
                    table = self.package.tree(target)
                    tags = [f"{M}calculatedColumnFormula", f"{M}totalsRowFormula"]
                    for one in table.iter(*tags):
                        yield one, name, None
        for part in list(self.package.parts):
            if re.fullmatch(r"xl/(charts|drawings)/[^/]+\.xml", part):
                for one in self.package.tree(part).iter("{*}f", f"{XDR}sp"):
                    if one.tag == f"{XDR}sp":
                        if one.get("textlink"):
                            yield (one, "textlink"), None, None
                    elif part.startswith("xl/charts/") and one.text:
                        yield one, None, None

    # Sheets as a whole

    def check_new_name(self, name: str) -> None:
        if name.lower() in [one.lower() for one in self.names()]:
            raise NotPossible(f"There is already a sheet {name!r}.")

    def rename(self, change: RenameSheet) -> str:
        entry = self.find(change.sheet)
        old = entry.get("name")
        if old.lower() != change.new_name.lower():
            self.check_new_name(change.new_name)
        for one, _, _ in list(self.formulas()):
            formula = get(one)
            if formula and "!" in formula:
                put(one, renamed(formula, old, change.new_name))
        for part in self.package.parts:
            if part.startswith("xl/pivotCache/pivotCacheDefinition"):
                for source in self.package.tree(part).iter(f"{M}worksheetSource"):
                    if (source.get("sheet") or "").lower() == old.lower():
                        source.set("sheet", change.new_name)
        entry.set("name", change.new_name)
        self.forget_titles()
        return f"The sheet {old!r} is now called {change.new_name!r}"

    def delete_sheet(self, change: DeleteSheet) -> str:
        entry = self.find(change.deleted_sheet)
        name, entries = entry.get("name"), self.entries()
        others = [one for one in entries if one is not entry]
        if not any(one.get("state", "visible") == "visible" for one in others):
            raise NotPossible("It is the only visible sheet.")
        at = entries.index(entry)
        own = self.targets[entry.get(f"{R}id")][1]
        defined = list(self.root.iter(f"{M}definedName"))
        for one in defined:
            if one.get("localSheetId") == str(at):
                one.getparent().remove(one)
        charts = self.charts_of(own)
        for one, place, _ in list(self.formulas()):
            element = one[0] if isinstance(one, tuple) else one
            is_own = place == name or element.getroottree().getroot() in charts
            if not is_own and name.lower() in sheets_in(get(one) or ""):
                where = f"the sheet {place!r}" if place else "a chart or a defined name"
                raise NotPossible(f"{where} uses the sheet {name!r}. Change that first.")
        for part in self.package.parts:
            if part.startswith("xl/pivotCache/pivotCacheDefinition"):
                for source in self.package.tree(part).iter(f"{M}worksheetSource"):
                    if (source.get("sheet") or "").lower() == name.lower():
                        raise NotPossible(f"A pivot table uses the sheet {name!r}.")
        for one in self.root.iter(f"{M}definedName"):
            number = one.get("localSheetId")
            if number is not None and int(number) > at:
                one.set("localSheetId", str(int(number) - 1))
        for view in self.root.iter(f"{M}workbookView"):
            for key in ("activeTab", "firstSheet"):
                number = int(view.get(key, 0))
                if number > at or number >= len(others):
                    view.set(key, str(max(number - 1, 0)))
        before = self.package.reachable()
        number = entry.get(f"{R}id")
        entry.getparent().remove(entry)
        for relation, _, _ in self.package.relations(BOOK):
            if relation.get("Id") == number:
                relation.getparent().remove(relation)
        # Nothing of the sheet should stay in the file.
        for part in before - self.package.reachable():
            self.package.remove(part)
        for part in [one for one in self.package.parts if one.endswith(".rels")]:
            folder, _, file = part.partition("_rels/")
            if file != ".rels" and folder + file.removesuffix(".rels") not in self.package.parts:
                self.package.remove(part)
        self.forget_titles()
        return f"The sheet {name!r} is deleted"

    def charts_of(self, part: str) -> list[Any]:
        """The roots of all drawings and charts of a sheet."""
        found = []
        for _, kind, target in self.package.relations(part):
            if kind == "drawing" and target in self.package.parts:
                found.append(self.package.tree(target))
                found += [
                    self.package.tree(inner)
                    for _, _, inner in self.package.relations(target)
                    if inner.startswith("xl/charts/") and inner in self.package.parts
                ]
        return found

    def add_sheet(self, change: AddSheet) -> str:
        """Made like a new workbook with one sheet, from which it then comes over."""
        name = change.new_sheet.name
        self.check_new_name(name)
        source = Package(making.render(Workbook(title=name, sheets=[change.new_sheet])))
        tree = source.tree("xl/worksheets/sheet1.xml")
        styles = join_styles(self.styles, source.tree("xl/styles.xml"))
        strings = (
            [text_of(one) for one in source.tree("xl/sharedStrings.xml")]
            if ("xl/sharedStrings.xml" in source.parts)
            else []
        )
        for column in tree.iter(f"{M}col"):
            if column.get("style"):
                column.set("style", str(styles[int(column.get("style"))]))
        for cell in tree.iter(f"{M}c"):
            cell.set("s", str(styles[int(cell.get("s", 0))]))
            if cell.get("t") == "s":
                text = strings[int(cell.find(f"{M}v").text)]
                write_text(cell, text)
        for view in tree.iter(f"{M}sheetView"):
            view.attrib.pop("tabSelected", None)
        drawing = tree.find(f"{M}drawing")
        part = self.package.free_name("xl/worksheets/sheet%d.xml")
        self.package.add(part, etree.tostring(tree), source.kind("xl/worksheets/sheet1.xml"))
        if drawing is not None:
            self.add_drawing(source, part)
        relation = self.package.relate(BOOK, part, "worksheet")
        self.targets[relation] = ("worksheet", part)
        sheets = self.root.find(f"{M}sheets")
        number = max(int(one.get("sheetId")) for one in sheets) + 1
        entry = etree.SubElement(sheets, f"{M}sheet", name=name, sheetId=str(number))
        entry.set(f"{R}id", relation)
        self.add_names(source, len(sheets) - 1)
        self.forget_titles()
        return f"New sheet {name!r} with {count(len(change.new_sheet.rows), 'row')}"

    def add_drawing(self, source: Package, part: str) -> None:
        drawing = self.package.free_name("xl/drawings/drawing%d.xml")
        chart = self.package.free_name("xl/charts/chart%d.xml")
        for old, new in [("xl/drawings/drawing1.xml", drawing), ("xl/charts/chart1.xml", chart)]:
            self.package.add(new, source.parts[old], source.kind(old))
        chart_id = self.package.relate(drawing, chart, "chart")
        for one in self.package.tree(drawing).iter("{*}chart"):
            one.set(f"{R}id", chart_id)
        drawing_id = self.package.relate(part, drawing, "drawing")
        self.package.tree(part).find(f"{M}drawing").set(f"{R}id", drawing_id)

    def add_names(self, source: Package, at: int) -> None:
        """Those for the filter and for the rows that come on every printed page."""
        new = [deepcopy(one) for one in source.tree(BOOK).iter(f"{M}definedName")]
        if not new:
            return
        names = self.root.find(f"{M}definedNames")
        if names is None:
            names = etree.Element(f"{M}definedNames")
            later = ["calcPr", "oleSize", "customWorkbookViews", "pivotCaches", "fileRecoveryPr"]
            later += ["webPublishing", "smartTagPr", "smartTagTypes", "webPublishObjects", "extLst"]
            place = next((one for one in self.root if etree.QName(one).localname in later), None)
            if place is None:
                self.root.append(names)
            else:
                place.addprevious(names)
        for one in new:
            one.set("localSheetId", str(at))
            names.append(one)

    def forget_titles(self) -> None:
        """A copy of the names of the sheets, only for programs that do not open the file."""
        if "docProps/app.xml" in self.package.parts:
            tree = self.package.tree("docProps/app.xml")
            for one in [*tree.iter("{*}TitlesOfParts"), *tree.iter("{*}HeadingPairs")]:
                tree.remove(one)

    # The end

    def finish(self) -> None:
        """Results that were stored can be wrong now. Programs calculate those that are missing."""
        for _, part in self.worksheets():
            for cell in self.package.tree(part).iter(f"{M}c"):
                formula, value = cell.find(f"{M}f"), cell.find(f"{M}v")
                # Without the other file, nothing could calculate it.
                if formula is None or value is None or OTHER_FILE.search(formula.text or ""):
                    continue
                cell.remove(value)
                cell.attrib.pop("t", None)
        self.forget_strings()
        for relation, kind, target in self.package.relations(BOOK):
            if kind == "calcChain":
                relation.getparent().remove(relation)
                if target in self.package.parts:
                    self.package.remove(target)
        calculation = self.root.find(f"{M}calcPr")
        if calculation is None:
            calculation = etree.Element(f"{M}calcPr")
            before = ("definedNames", "externalReferences", "functionGroups", "sheets")
            found = (self.root.find(f"{M}{tag}") for tag in before)
            next(one for one in found if one is not None).addnext(calculation)
        calculation.set("fullCalcOnLoad", "1")

    def forget_strings(self) -> None:
        """What was deleted should not stay in the list of all texts."""
        parts = [target for kind, target in self.targets.values() if kind == "sharedStrings"]
        if not parts or parts[0] not in self.package.parts:
            return
        used = set()
        for _, part in self.worksheets():
            for cell in self.package.tree(part).iter(f"{M}c"):
                if cell.get("t") == "s":
                    used.add(cell.findtext(f"{M}v"))
        for number, one in enumerate(self.package.tree(parts[0]).findall(f"{M}si")):
            if str(number) not in used:
                for child in list(one):
                    one.remove(child)
                etree.SubElement(one, f"{M}t")

    def notes(self) -> list[str]:
        if any(name.startswith("xl/pivotTables/") for name in self.package.parts):
            return ["The pivot tables show the old numbers until the user refreshes them in Excel"]
        return []

    def string(self, number: int) -> str:
        if self.strings is None:
            tree = self.package.tree(self.part_of_kind("sharedStrings"))
            self.strings = [text_of(one) for one in tree.findall(f"{M}si")]
        return self.strings[number]


def get(one: Any) -> str | None:
    return one[0].get(one[1]) if isinstance(one, tuple) else one.text


def put(one: Any, formula: str) -> None:
    if get(one) == formula:
        return
    if isinstance(one, tuple):
        one[0].set(one[1], formula)
    else:
        one.text = formula


def text_of(element: Any) -> str:
    """Without the reading aids of Asian languages."""
    parts = [*element.findall(f"{M}t"), *element.findall(f"{M}r/{M}t")]
    return "".join(one.text or "" for one in parts)


def write_text(cell: Any, text: str) -> None:
    for child in list(cell):
        cell.remove(child)
    cell.set("t", "inlineStr")
    inner = etree.SubElement(etree.SubElement(cell, f"{M}is"), f"{M}t")
    inner.text = text
    inner.set(SPACE, "preserve")


class Cells:
    """One sheet."""

    def __init__(self, book: Book, name: str, part: str) -> None:
        self.book, self.name, self.part = book, name, part
        self.tree = book.package.tree(part)
        self.data = self.tree.find(f"{M}sheetData")
        self.index: dict[int, Any] = {}
        # The areas that one value or one formula fills.
        self.joined: list[tuple[str, bool]] | None = None

    def make_ready(self) -> None:
        """Files may leave out the numbers of rows and cells that follow each other."""
        row = 0
        for one in self.data:
            row = int(one.get("r", row + 1))
            one.set("r", str(row))
            column = 0
            for cell in one:
                column = split(cell.get("r"))[0] if cell.get("r") else column + 1
                cell.set("r", f"{get_column_letter(column)}{row}")

    def rows(self) -> dict[int, Any]:
        return {int(one.get("r")): one for one in self.data}

    def row(self, number: int, make: bool = False) -> Any:
        if not self.index:
            self.index = self.rows()
        if number in self.index or not make:
            return self.index.get(number)
        before = self.index.get(number - 1)
        if before is None:
            lower = (one for one in reversed(self.data) if int(one.get("r")) < number)
            before = next(lower, None)
        new = etree.Element(f"{M}row", r=str(number))
        if before is None:
            self.data.insert(0, new)
        else:
            before.addnext(new)
        self.index[number] = new
        return new

    def last_row(self) -> int:
        ends = [corners(table.get("ref"))[3] for table in self.tables()]
        return max([0, *ends, *(int(one.get("r")) for one in self.data if len(one))])

    def last_column(self) -> int:
        ends = [corners(table.get("ref"))[2] for table in self.tables()]
        cells = (split(row[-1].get("r"))[0] for row in self.data if len(row))
        return max([1, *ends, *cells])

    def cell(self, column: int, row: int, make: bool = False) -> Any:
        parent = self.row(row, make)
        if parent is None:
            return None
        before = None
        for one in parent:
            at = split(one.get("r"))[0]
            if at == column:
                return one
            if at > column:
                break
            before = one
        if not make:
            return None
        # Which columns the row has, only to read it faster.
        parent.attrib.pop("spans", None)
        new = etree.Element(f"{M}c", r=f"{get_column_letter(column)}{row}")
        if before is None:
            parent.insert(0, new)
        else:
            before.addnext(new)
        return new

    def shown(self, column: int, row: int) -> str:
        """For the outline."""
        cell = self.cell(column, row)
        if cell is None:
            return "empty"
        formula = cell.find(f"{M}f")
        if formula is not None:
            return f"={formula.text}" if formula.text else "a formula"
        if cell.get("t") == "inlineStr":
            return quote(text_of(cell.find(f"{M}is")))
        value = cell.findtext(f"{M}v")
        if value is None:
            return "empty"
        if cell.get("t") == "s":
            return quote(self.book.string(int(value)))
        if cell.get("t", "n") == "n" and self.book.styles.is_time(int(cell.get("s", 0))):
            days = float(value)
            # With the day, if it has one.
            return show(days) if days < 20_000 else value
        return value

    def look_of_place(self, column: int, row: int) -> int | None:
        """What a cell that is not in the file looks like, from its row or its column."""
        parent = self.row(row)
        if parent is not None and parent.get("customFormat") in ("1", "true"):
            return int(parent.get("s", 0)) or None
        for one in self.tree.iter(f"{M}col"):
            if int(one.get("min")) <= column <= int(one.get("max")):
                return int(one.get("style", 0)) or None
        return None

    def set(self, column: int, row: int, value: Any, style: int | None, is_new: bool = False):
        """Without a style, the cell keeps its own."""
        place = f"{get_column_letter(column)}{row}"
        for area, is_formula in self.joined_areas():
            if not is_in(column, row, area):
                continue
            if is_formula:
                raise NotPossible(f"{place} belongs to a formula for several cells, {area}.")
            if area.split(":")[0] != place:
                raise NotPossible(
                    f"{place} belongs to the joined cells {area}. Use {area.split(':')[0]}."
                )
        cell = self.cell(column, row)
        was_there = cell is not None
        if value is None or value == "":
            if not was_there:
                return
        elif not was_there:
            if style is None:
                style = self.look_of_place(column, row)
            cell = self.cell(column, row, make=True)
            if style is None and not is_new:
                left = self.cell(column - 1, row) if column > 1 else None
                if left is not None and left.get("s"):
                    # Its look, but not its kind of numbers.
                    style = self.book.styles.general(int(left.get("s")))
        old = cell.find(f"{M}f")
        if old is not None and old.get("t") == "shared":
            self.spell_out()
        had_number = cell.find(f"{M}v") is not None and cell.get("t", "n") == "n"
        if style is not None:
            cell.set("s", str(style))
        look = int(cell.get("s", 0))
        for child in list(cell):
            cell.remove(child)
        for key in ("t", "cm", "vm"):
            cell.attrib.pop(key, None)
        if value is None or value == "":
            return
        if isinstance(value, str) and value.startswith("="):
            # With the prefixes that files need for functions from after 2007.
            formula = WRITER._prepare_formula(value, True)
            etree.SubElement(cell, f"{M}f").text = formula
            return
        if isinstance(value, str) and (number := self.as_date(value, look)) is not None:
            value = number
        elif isinstance(value, str) and had_number and NUMBER.fullmatch(value):
            value = float(value)
        if isinstance(value, str):
            write_text(cell, value[1:] if value.startswith("'=") else value)
        else:
            short = f"{value:.15g}"
            text = short if float(short) == value else repr(value)
            etree.SubElement(cell, f"{M}v").text = text

    def as_date(self, text: str, style: int) -> float | None:
        """The number for a day or a time, if the format of the cell is made for it."""
        styles, epoch = self.book.styles, self.book.epoch
        try:
            if DAY.fullmatch(text):
                is_day = styles.is_date(style)
                return to_excel(date.fromisoformat(text), epoch) if is_day else None
            if styles.is_time(style):
                time = parse(text)
                return moment(text, epoch) if time is None else time
        except ValueError:
            raise NotPossible(f"{text!r} is not a date.") from None
        return None

    def spell_out(self) -> None:
        """Gives every cell its own formula, where several share one."""
        shared = {}
        for cell in self.data.iter(f"{M}c"):
            formula = cell.find(f"{M}f")
            if formula is None or formula.get("t") != "shared":
                continue
            number = formula.get("si")
            if formula.text:
                shared[number] = Translator(f"={formula.text}", origin=cell.get("r"))
            elif number in shared:
                formula.text = shared[number].translate_formula(cell.get("r"))[1:]
            else:
                raise NotPossible(f"The formula in {cell.get('r')} is damaged.")
            for key in ("t", "si", "ref"):
                formula.attrib.pop(key, None)

    def joined_areas(self) -> list[tuple[str, bool]]:
        if self.joined is None:
            self.joined = [(one.get("ref"), False) for one in self.tree.iter(f"{M}mergeCell")]
            for formula in self.data.iter(f"{M}f"):
                area = formula.get("ref")
                if area and ":" in area and formula.get("t") != "shared":
                    self.joined.append((area, True))
        return self.joined

    # Rows

    def tables(self) -> Iterator[Any]:
        for _, kind, target in self.book.package.relations(self.part):
            if kind == "table" and target in self.book.package.parts:
                yield self.book.package.tree(target)

    def check_headers(self, cells: list[str]) -> None:
        for table in self.tables():
            left, upper, right, _ = corners(table.get("ref"))
            if table.get("headerRowCount") == "0":
                continue
            for cell in cells:
                column, row = split(cell)
                if row == upper and left <= column <= right:
                    raise NotPossible(
                        f"{cell} is a header of the table {table.get('displayName')!r}, which "
                        "formulas use as a name. It cannot be changed here."
                    )

    def check_deletion(self, first: int, last: int) -> None:
        for table in self.tables():
            _, upper, _, lower = corners(table.get("ref"))
            name = table.get("displayName")
            if table.get("headerRowCount") != "0" and first <= upper <= last:
                raise NotPossible(f"Row {upper} has the headers of the table {name!r}.")
            totals = int(table.get("totalsRowCount", 0))
            if totals and first <= lower <= last:
                raise NotPossible(f"Row {lower} has the totals of the table {name!r}.")
            start = upper + (table.get("headerRowCount") != "0")
            if first <= start and last >= lower - totals:
                raise NotPossible(f"The table {name!r} would have no rows.")
        for _, kind, target in self.book.package.relations(self.part):
            if kind in ("comments", "threadedComment"):
                for one in self.book.package.tree(target).iter("{*}comment", "{*}threadedComment"):
                    row = split(one.get("ref"))[1]
                    if first <= row <= last:
                        raise NotPossible(f"{one.get('ref')} has a comment, which would be lost.")

    def check_move(self, move: Move) -> None:
        for _, kind, _ in self.book.package.relations(self.part):
            if kind in ("pivotTable", "ctrlProp", "oleObject", "control"):
                what = "a pivot table" if kind == "pivotTable" else "buttons or other objects"
                raise NotPossible(
                    f"The sheet {self.name!r} has {what}, so its rows cannot be added or deleted."
                )
        for formula in self.data.iter(f"{M}f"):
            area = formula.get("ref")
            if formula.get("t") in ("array", "dataTable") and area and ":" in area:
                _, upper, _, lower = corners(area)
                gone = move.after - move.count
                is_cut = (
                    upper <= move.after < lower
                    if move.count > 0
                    else (upper <= gone and lower > move.after)
                )
                if is_cut:
                    raise NotPossible(f"The cells {area} have one formula together.")

    def look_for(self, after: int) -> Any:
        """The row that new rows look like. The first one of a sheet is often a header."""
        rows = self.rows()
        filled = [number for number, one in rows.items() if len(one)]
        below = rows.get(after + 1)
        is_header = not filled or after <= min(filled)
        if is_header and below is not None and len(below):
            return deepcopy(below)
        for table in self.tables():
            # Below the headers of a table in the middle of a sheet.
            if after == corners(table.get("ref"))[1] and below is not None:
                return deepcopy(below)
        return deepcopy(rows.get(after))

    def copy_look(self, look: Any, row: int) -> None:
        new = self.row(row, make=True)
        if look is None:
            return
        for key in ("s", "customFormat", "ht", "customHeight"):
            if look.get(key) is not None:
                new.set(key, look.get(key))
        for cell in look:
            if cell.get("s"):
                column = split(cell.get("r"))[0]
                self.cell(column, row, make=True).set("s", cell.get("s"))

    def move(self, move: Move) -> None:
        """Everything of the sheet that is bound to rows, besides its formulas."""
        self.index, self.joined = {}, None
        for one in self.data:
            row = move.row(int(one.get("r")))
            one.set("r", str(row))
            for cell in one:
                cell.set("r", f"{get_column_letter(split(cell.get('r'))[0])}{row}")
                formula = cell.find(f"{M}f")
                if formula is not None and formula.get("ref"):
                    formula.set("ref", move.cells(formula.get("ref"), False) or cell.get("r"))
        for selection in self.tree.iter(f"{M}selection"):
            selection.attrib.pop("activeCell", None)
            selection.attrib.pop("sqref", None)
        growing = {"conditionalFormatting", "dataValidation", "autoFilter", "ignoredError"}
        growing |= {"protectedRange", "sortState", "sortCondition"}
        for one in [one for child in self.tree if child is not self.data for one in child.iter()]:
            if not isinstance(one.tag, str):
                continue
            name = etree.QName(one).localname
            if one.tag == f"{XM}sqref" and one.text:
                one.text = move.areas(one.text, True)
                if not one.text:
                    self.drop_extension(one.getparent())
            for key in ("ref", "sqref"):
                if one.get(key) is None or name == "dimension":
                    continue
                areas = move.areas(one.get(key), name in growing)
                is_single = name == "mergeCell" and len(set(areas.split(":"))) == 1
                if not areas or is_single:
                    self.drop(one)
                else:
                    one.set(key, areas)
            if name == "brk" and one.getparent().tag == f"{M}rowBreaks":
                one.set("id", str(move.row(int(one.get("id", 0))) or move.after))
        dimension = self.tree.find(f"{M}dimension")
        if dimension is not None:
            # Only a hint, which would be wrong after other edits, too.
            self.tree.remove(dimension)
        for table in self.tables():
            has_totals = int(table.get("totalsRowCount", 0)) > 0
            for one in [table, *table.iter(f"{M}autoFilter", f"{M}sortState", f"{M}sortCondition")]:
                if one.get("ref"):
                    grows = not has_totals or one is not table
                    one.set("ref", move.cells(one.get("ref"), grows) or one.get("ref"))
        self.move_drawings(move)
        self.move_comments(move)

    def drop(self, one: Any) -> None:
        parent = one.getparent()
        if parent is None:
            return
        parent.remove(one)
        if len(parent) == 0 and parent.tag in (
            f"{M}mergeCells",
            f"{M}dataValidations",
            f"{M}hyperlinks",
            f"{M}protectedRanges",
            f"{M}ignoredErrors",
        ):
            parent.getparent().remove(parent)
        elif parent.get("count"):
            parent.set("count", str(len(parent)))

    def drop_extension(self, one: Any) -> None:
        """Such as a sparkline, with what is empty then."""
        parent = one.getparent()
        if parent is None:
            return
        parent.remove(one)
        if not any(child.tag == one.tag for child in parent) and parent.tag != f"{M}extLst":
            self.drop_extension(parent)

    def move_drawings(self, move: Move) -> None:
        """Pictures and charts keep their size."""
        for _, kind, target in self.book.package.relations(self.part):
            if kind != "drawing" or target not in self.book.package.parts:
                continue
            for anchor in self.book.package.tree(target):
                start, end = anchor.find(f"{XDR}from/{XDR}row"), anchor.find(f"{XDR}to/{XDR}row")
                if start is None or anchor.get("editAs") == "absolute":
                    continue
                # They count from 0.
                old = int(start.text)
                new = (move.row(old + 1) or move.after + 1) - 1
                start.text = str(new)
                if end is not None:
                    end.text = str(int(end.text) + new - old)

    def move_comments(self, move: Move) -> None:
        for _, kind, target in self.book.package.relations(self.part):
            if target not in self.book.package.parts:
                continue
            if kind in ("comments", "threadedComment"):
                for one in self.book.package.tree(target).iter("{*}comment", "{*}threadedComment"):
                    one.set("ref", move.cells(one.get("ref"), False) or one.get("ref"))
            elif kind == "vmlDrawing":
                try:
                    tree = self.book.package.tree(target)
                except etree.XMLSyntaxError:
                    raise NotPossible("Its comments are in a format that cannot be read.") from None
                for row in tree.iter(f"{VML}Row"):
                    old = int(row.text)
                    new = (move.row(old + 1) or move.after + 1) - 1
                    row.text = str(new)
                    anchor = row.getparent().find(f"{VML}Anchor")
                    if anchor is not None and anchor.text:
                        # The left column, its offset, the top row, its offset, and the other end.
                        numbers = [int(float(one)) for one in anchor.text.split(",")]
                        for at in (2, 6):
                            numbers[at] = max(numbers[at] + new - old, 0)
                        anchor.text = ", ".join(map(str, numbers))
