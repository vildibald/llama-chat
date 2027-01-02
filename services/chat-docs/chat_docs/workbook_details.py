"""What a sheet looks like, for `details`."""

from collections.abc import Iterator
from io import BytesIO
from typing import Any

from openpyxl.utils import get_column_letter

from .areas import Areas, columns, joined
from .edit_workbook import Book, Cells, M, corners, text_of
from .matching import NotPossible
from .read import MAX_CHARS, table
from .styles import Styles
from .text import count

MAX_AREAS = 60
MAX_LISTED = 50


def workbook(content: bytes, sheet: str | None, cells: str | None, limit: int) -> str:
    book = Book(content)
    if sheet is None:
        return "\n".join(overview(book))
    found = book.sheet(sheet)
    area = corners(cells) if cells else None
    if area and (area[0] > area[2] or area[1] > area[3]):
        raise NotPossible(f"{cells} has to go from the upper left cell to the lower right one.")
    formats, rows = contents(content, found.name, area)
    look = [f'Sheet "{found.name}"' + (f", cells {cells}" if cells else "")]
    look += [f"{name}: {text}" for name, text in described(book, found, area, formats) if text]
    head = "\n".join(look)[: limit // 2] + "\n"
    if not rows:
        return head + "\n[No values]"
    left, out = limit - len(head), []
    for row in rows:
        if len(row) >= left:
            number = row.partition(" | ")[0]
            if not out:
                out.append(row[:left])
            first, _, last, lower = area or (1, 1, found.last_column(), found.last_row())
            if number.isdecimal() and int(number) < lower:
                rest = f"{get_column_letter(first)}{number}:{get_column_letter(last)}{lower}"
                out.append(f"[Cut here. Read on with cells {rest}.]")
            else:
                out.append("[Cut here. Read fewer columns at once.]")
            break
        left -= len(row) + 1
        out.append(row)
    return "\n".join([head, *out])


def overview(book: Book) -> Iterator[str]:
    parts = dict(book.worksheets())
    for entry in book.entries():
        name, state = entry.get("name"), entry.get("state", "visible")
        hidden = "" if state == "visible" else " (hidden)"
        if name not in parts:
            yield f'- "{name}"{hidden}: a chart or something else without cells'
            continue
        cells = book.cells_of(name, parts[name])
        size = f"A1:{get_column_letter(cells.last_column())}{cells.last_row()}"
        yield f'- "{name}"{hidden}: {size if cells.last_row() else "empty"}'
    names = [one for one in book.root.iter(f"{M}definedName") if one.get("hidden") != "1"]
    if names:
        yield f"Names: {listed([f'{one.get("name")} = {one.text}' for one in names])}"


def contents(
    content: bytes, name: str, area: tuple[int, int, int, int] | None
) -> tuple[Areas, list[str]]:
    from openpyxl import load_workbook

    formulas = load_workbook(BytesIO(content), read_only=True)
    results = load_workbook(BytesIO(content), read_only=True, data_only=True)
    sheet, values = formulas[name], results[name]
    sheet.reset_dimensions()
    values.reset_dimensions()
    place = (
        dict(zip(("min_col", "min_row", "max_col", "max_row"), area, strict=True)) if area else {}
    )
    formats, rows, left = Areas(), [], MAX_CHARS
    for row in table(sheet, values, formats, formulas.epoch, **place):
        rows.append(row)
        left -= len(row)
        if left < 0:
            break
    return formats, rows


def described(
    book: Book, sheet: Cells, area: tuple[int, int, int, int] | None, formats: Areas
) -> Iterator[tuple[str, str]]:
    tree, styles = sheet.tree, book.styles
    left, upper, right, lower = area or (1, 1, 1 << 20, 1 << 20)
    yield "Number formats", formats.summary(MAX_AREAS)
    widths, hidden, whole = Areas(), [], Areas()
    for one in tree.iter(f"{M}col"):
        first, last = max(int(one.get("min")), left), min(int(one.get("max")), right)
        if first > last:
            continue
        if one.get("hidden") in ("1", "true"):
            hidden.append(columns(first, last))
        elif one.get("width"):
            widths.add_columns(first, last, f"{float(one.get('width')):.3g}")
        code = styles.code(styles.format_of(int(one.get("style", 0))))
        if code != "General":
            whole.add_columns(first, last, code)
    yield "Number formats of whole columns, which new cells get", whole.summary(MAX_AREAS)
    bold, fills, colors, heights = Areas(), Areas(), Areas(), []
    looks: dict[int, tuple[bool, str, str]] = {}
    for row in sheet.data:
        number = int(row.get("r"))
        if not upper <= number <= lower:
            continue
        if row.get("hidden") in ("1", "true"):
            heights.append(number)
        for cell in row:
            column = corners(cell.get("r"))[0]
            if not left <= column <= right:
                continue
            style = int(cell.get("s", 0))
            if style not in looks:
                looks[style] = look_of(styles, style)
            for areas, what in zip((bold, fills, colors), looks[style], strict=True):
                if what:
                    areas.add(column, number, "" if what is True else what)
    yield "Bold", bold.summary(MAX_AREAS)
    yield "Fills", fills.summary(MAX_AREAS)
    yield "Font colors", colors.summary(MAX_AREAS)
    yield "Widths", widths.summary(MAX_AREAS)
    yield "Hidden columns", listed(hidden)
    yield "Hidden rows", listed([f"{a}-{b}" if a < b else str(a) for a, b in joined(heights)])
    yield "Joined cells", listed([one.get("ref") for one in tree.iter(f"{M}mergeCell")])
    for pane in tree.iter(f"{M}pane"):
        if pane.get("state", "").startswith("frozen") and pane.get("topLeftCell"):
            column, row = corners(pane.get("topLeftCell"))[:2]
            yield "Frozen", f"{count(row - 1, 'row')}, {count(column - 1, 'column')}"
    yield "Filter", listed([one.get("ref") for one in tree.findall(f"{M}autoFilter")])
    tables = [f"{one.get('displayName')} {one.get('ref')}" for one in sheet.tables()]
    yield "Tables", listed(tables)
    yield "Conditional formats", listed(list(conditions(tree)))
    yield "Rules for input", listed(list(rules(tree)))
    yield "Comments", listed(list(comments(book, sheet)))
    yield "Objects", listed(list(objects(book, sheet)))
    used = [one for one in book.root.iter(f"{M}definedName") if one.get("hidden") != "1"]
    yield "Names in the workbook", listed([f"{one.get('name')} = {one.text}" for one in used])
    if tree.find(f"{M}sheetProtection") is not None:
        yield "Protection", "the sheet is protected"


def listed(texts: list[str]) -> str:
    shown = "; ".join(" ".join(one.split())[:300] for one in texts[:MAX_LISTED])
    more = len(texts) - MAX_LISTED
    return shown + (f"; and {more} more" if more > 0 else "")


def look_of(styles: Styles, style: int) -> tuple[bool, str, str]:
    """Whether it is bold, its fill and the color of its font."""
    combinations = styles.there("cellXfs")
    if style >= len(combinations):
        return False, "", ""
    one = combinations[style]
    fonts, fills = styles.there("fonts"), styles.there("fills")
    font, fill = int(one.get("fontId", 0)), int(one.get("fillId", 0))
    is_bold, letters, ground = False, "", ""
    if font < len(fonts):
        bold = fonts[font].find(f"{M}b")
        is_bold = bold is not None and bold.get("val", "1") not in ("0", "false")
        # That of the first font is the usual one.
        letters = color(fonts[font].find(f"{M}color"))
        letters = "" if letters == color(fonts[0].find(f"{M}color")) else letters
    if fill < len(fills):
        pattern = fills[fill].find(f"{M}patternFill")
        if pattern is not None and pattern.get("patternType", "none") not in ("none", "gray125"):
            ground = color(pattern.find(f"{M}fgColor")) or pattern.get("patternType")
        elif fills[fill].find(f"{M}gradientFill") is not None:
            ground = "gradient"
    return is_bold, ground, letters


def color(one: Any) -> str:
    if one is None:
        return ""
    if one.get("rgb"):
        return f"#{one.get('rgb')[-6:]}"
    if one.get("theme"):
        tint = float(one.get("tint", 0))
        return f"theme {one.get('theme')}" + (f" {tint:+.0%}" if tint else "")
    return f"color {one.get('indexed')}" if one.get("indexed") else ""


def conditions(tree: Any) -> Iterator[str]:
    for one in tree.iter(f"{M}conditionalFormatting"):
        for rule in one.iter(f"{M}cfRule"):
            formulas = ", ".join(each.text or "" for each in rule.findall(f"{M}formula"))
            words = [one.get("sqref", ""), rule.get("type", ""), rule.get("operator", ""), formulas]
            yield " ".join(word for word in words if word)


def rules(tree: Any) -> Iterator[str]:
    for one in tree.iter(f"{M}dataValidation"):
        formulas = [one.findtext(f"{M}formula1"), one.findtext(f"{M}formula2")]
        # Without an operator, between is meant, which a list does not have.
        words = [one.get("sqref", ""), one.get("type", "any"), one.get("operator", "")]
        yield " ".join(word for word in [*words, ", ".join(filter(None, formulas))] if word)


def comments(book: Book, sheet: Cells) -> Iterator[str]:
    for _, kind, target in book.package.relations(sheet.part):
        if kind == "comments" and target in book.package.parts:
            for one in book.package.tree(target).iter(f"{M}comment"):
                yield f"{one.get('ref')}: {text_of(one.find(f'{M}text'))}"


def objects(book: Book, sheet: Cells) -> Iterator[str]:
    relations = list(book.package.relations(sheet.part))
    for _, kind, target in relations:
        if kind == "drawing" and target in book.package.parts:
            inner = [kind for _, kind, _ in book.package.relations(target)]
            for name, word in [("chart", "chart"), ("image", "picture")]:
                if number := inner.count(name):
                    yield count(number, word)
    if number := [kind for _, kind, _ in relations].count("pivotTable"):
        yield count(number, "pivot table")
