"""The styles of a workbook: a cell has the number of a combination in `cellXfs`."""

from copy import deepcopy
from typing import Any

from lxml import etree
from openpyxl.styles.numbers import BUILTIN_FORMATS, is_date_format

from .times import is_time

M = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"
# The order of what a file can leave out.
ORDER = ["numFmts", "fonts", "fills", "borders", "cellStyleXfs", "cellXfs"]
# The first number for formats that are not built in.
OWN = 164


class Styles:
    def __init__(self, root: Any) -> None:
        self.root = root
        self.known: dict[int, int] = {}

    def there(self, name: str) -> list[Any]:
        found = self.root.find(f"{M}{name}")
        return [] if found is None else list(found)

    def group(self, name: str) -> Any:
        found = self.root.find(f"{M}{name}")
        if found is None:
            found = etree.Element(f"{M}{name}", count="0")
            later = ORDER[ORDER.index(name) + 1 :]
            place = next((one for one in self.root if etree.QName(one).localname in later), None)
            if place is None:
                self.root.append(found)
            else:
                place.addprevious(found)
        return found

    def add(self, name: str, element: Any) -> int:
        all_of_them = self.group(name)
        all_of_them.append(element)
        all_of_them.set("count", str(len(all_of_them)))
        return len(all_of_them) - 1

    def code(self, number: int) -> str:
        for one in self.there("numFmts"):
            if one.get("numFmtId") == str(number):
                return one.get("formatCode", "")
        return BUILTIN_FORMATS.get(number, "General")

    def format_of(self, style: int) -> int:
        combinations = self.there("cellXfs")
        return int(combinations[style].get("numFmtId", 0)) if style < len(combinations) else 0

    def is_date(self, style: int) -> bool:
        number = self.format_of(style)
        # Built in, but different in each language.
        return 27 <= number <= 36 or 50 <= number <= 58 or bool(is_date_format(self.code(number)))

    def is_time(self, style: int) -> bool:
        number = self.format_of(style)
        # Built in, but different in each language.
        return number in (32, 33, 34, 35, 55, 56) or is_time(self.code(number))

    def general(self, style: int) -> int:
        """The same look, but with plain numbers."""
        if self.format_of(style) == 0:
            return style
        if style not in self.known:
            new = deepcopy(self.group("cellXfs")[style])
            new.set("numFmtId", "0")
            new.attrib.pop("applyNumberFormat", None)
            self.known[style] = self.add("cellXfs", new)
        return self.known[style]


def join_styles(styles: Styles, other: Any) -> dict[int, int]:
    """Adds the styles of another workbook. Returns their new numbers."""
    source = Styles(other)
    numbers = {}
    for kind in ("fonts", "fills", "borders"):
        numbers[kind] = [styles.add(kind, deepcopy(one)) for one in source.there(kind)]
    used = [int(one.get("numFmtId")) for one in styles.there("numFmts")]
    formats, free = {}, max([OWN - 1, *used]) + 1
    for one in source.there("numFmts"):
        new = deepcopy(one)
        formats[one.get("numFmtId")] = str(free)
        new.set("numFmtId", str(free))
        styles.add("numFmts", new)
        free += 1
    out = {}
    for old, one in enumerate(source.there("cellXfs")):
        new = deepcopy(one)
        for key, kind in (("fontId", "fonts"), ("fillId", "fills"), ("borderId", "borders")):
            new.set(key, str(numbers[kind][int(one.get(key, 0))]))
        number = one.get("numFmtId", "0")
        new.set("numFmtId", formats.get(number, number))
        new.set("xfId", "0")
        out[old] = styles.add("cellXfs", new)
    return out
