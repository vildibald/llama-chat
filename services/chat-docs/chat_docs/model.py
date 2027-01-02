"""What a model may ask for. The descriptions are for it to read. Unknown fields are errors."""

import re
from collections.abc import Iterable
from datetime import date
from math import isfinite
from typing import Annotated, Any, Literal

from pydantic import BaseModel, BeforeValidator, ConfigDict, Field, model_validator

from .times import check_code, parse

MAX_CELLS = 50_000
# What fits on a slide of the neutral look. Templates are not measured.
SLIDE_LINES = 12
SLIDE_LINE = 75
COLUMN_LINE = 34
TABLE_LINE = 105

# What XML cannot contain.
CONTROL = re.compile("[\x00-\x08\x0b\x0c\x0e-\x1f\ud800-\udfff\ufffe\uffff]")
# They load data from elsewhere, or send data of the workbook there. INDIRECT hides the reference.
FOREIGN = re.compile(
    r"\b(INDIRECT|WEBSERVICE|FILTERXML|IMAGE|HYPERLINK|RTD|DDE|CALL|REGISTER(\.ID)?|SQL\.REQUEST"
    r"|COPILOT|PY|TRANSLATE|DETECTLANGUAGE|STOCKHISTORY|IMPORT\w+|CUBE\w+|GETPIVOTDATA)\s*\(",
    re.IGNORECASE,
)


def clean(value: Any) -> Any:
    return CONTROL.sub("", value) if isinstance(value, str) else value


Text = Annotated[str, BeforeValidator(clean)]
LongText = Annotated[Text, Field(max_length=20_000)]
Title = Annotated[Text, Field(min_length=1, max_length=200)]
MARKED = "The text, where **bold** and *italic* are possible."


class Strict(BaseModel):
    model_config = ConfigDict(extra="forbid", allow_inf_nan=False)


class Item(Strict):
    text: LongText
    level: Annotated[int, Field(ge=0, le=1, description="1 is below the item before")] = 0


def as_item(value: Any) -> Any:
    return {"text": value} if isinstance(value, str) else value


Items = Annotated[
    list[Annotated[Item, BeforeValidator(as_item, json_schema_input_type=Text | Item)]],
    Field(
        min_length=1,
        description="Texts, or objects to set the level. **bold** and *italic* are possible.",
    ),
]


def check_table(header: list[str], rows: list[list[str]]) -> None:
    for number, row in enumerate(rows, 1):
        if len(row) != len(header):
            raise ValueError(f"row {number} has {len(row)} cells, but the header has {len(header)}")


# Workbooks

Cell = float | Text | None


class Column(Strict):
    header: Annotated[Text, Field(min_length=1, max_length=255)]
    format: Annotated[
        Literal["text", "number", "integer", "currency", "percent", "date", "time", "duration"],
        Field(
            description="percent: 0.05 is 5 %. date: YYYY-MM-DD. time: of a day, as 8:30. "
            "duration: hours and minutes, as 8:30 or 30:00, also for their sums"
        ),
    ]
    currency: Annotated[
        str, Field(pattern="^[A-Z]{3}$", description="Code, only for the format currency")
    ] = "EUR"
    number_format: Annotated[
        Text | None,
        Field(
            max_length=200,
            description="How Excel shows the values, only if it should be different from the usual "
            "look of the format, such as dd.mm.yyyy or [h]:mm",
        ),
    ] = None

    @model_validator(mode="after")
    def check(self):
        if self.number_format:
            check_code(self.number_format)
        return self


class SheetChart(Strict):
    title: Title
    kind: Literal["column", "line", "pie"]
    categories: Annotated[Text, Field(description="The header of the column with the labels")]
    series: Annotated[
        list[Text], Field(min_length=1, description="The headers of the columns with the values")
    ]


class Sheet(Strict):
    name: Annotated[Text, Field(min_length=1, max_length=31, pattern=r"^[^\[\]:*?/\\]+$")]
    columns: Annotated[list[Column], Field(min_length=1, max_length=200)]
    rows: Annotated[
        list[list[Cell]],
        Field(
            description="One cell for each column. Outside of text columns, a cell can be a "
            'formula with English names and commas, such as "=B2*C2". Its result can be a text, '
            "too. The header is row 1, so the first of these rows is row 2"
        ),
    ]
    totals: Annotated[
        list[Text], Field(description="Headers of columns that get their sum in a last row")
    ] = []
    chart: SheetChart | None = None

    def index(self, header: str) -> int:
        return [column.header for column in self.columns].index(header)

    @model_validator(mode="after")
    def check(self):
        if self.name.startswith("'") or self.name.endswith("'") or self.name.lower() == "history":
            raise ValueError(f"Excel does not allow the name {self.name!r}")
        headers = [column.header for column in self.columns]
        if len({header.lower() for header in headers}) < len(headers):
            raise ValueError("every column needs a header of its own")
        named = [*self.totals]
        if self.chart:
            named += [self.chart.categories, *self.chart.series]
            if not self.rows:
                raise ValueError("a chart needs rows")
        if missing := [name for name in named if name not in headers]:
            raise ValueError(f"no such columns: {missing}")
        for number, row in enumerate(self.rows, 1):
            if len(row) != len(headers):
                raise ValueError(
                    f"row {number} has {len(row)} cells, but there are {len(headers)} columns"
                )
            for x, column in enumerate(self.columns):
                try:
                    row[x] = check_cell(column.format, row[x])
                except ValueError as error:
                    raise ValueError(f"row {number}, column {column.header!r}: {error}") from None
        return self


# A function or a cell. Other texts can begin with = as well.
CALCULATES = re.compile(
    r"=[\s(+-]*(?:[A-Z][A-Z0-9.]*\(|(?:'[^']+'!|\w+!)?\$?[A-Z]{1,3}\$?\d)", re.I
)


def is_formula(kind: str, cell: Cell) -> bool:
    return kind != "text" and isinstance(cell, str) and cell.startswith("=")


def check_cell(kind: str, cell: Cell) -> Cell:
    if cell is None or cell == "":
        return None
    if is_formula(kind, cell):
        check_formula(cell)
        return cell
    if kind == "text":
        if isinstance(cell, str) and len(cell) > 32_767:
            raise ValueError("a cell holds at most 32767 characters")
        if isinstance(cell, str) and CALCULATES.match(cell):
            raise ValueError(
                f"{cell!r} would not be calculated in a text column. Give a column with formulas "
                "the format number, also if the results are texts. Only if the user wants to read "
                "the formula itself, write ' before the ="
            )
        # As in Excel.
        return cell[1:] if isinstance(cell, str) and cell.startswith("'=") else cell
    if kind == "date":
        try:
            if date.fromisoformat(cell).year < 1900:
                raise ValueError
        except (TypeError, ValueError):
            raise ValueError(f"{cell!r} is not a date from 1900 on, as YYYY-MM-DD") from None
        return cell
    if kind in ("time", "duration"):
        days = parse(cell) if isinstance(cell, str) else None
        if days is None or (kind == "time" and days >= 1):
            raise ValueError(f"{cell!r} is not a {kind}. Write hours and minutes, such as '8:30'")
        return cell
    try:
        number = float(cell)
    except ValueError:
        number = float("nan")
    if not isfinite(number):
        raise ValueError(f"{cell!r} is not a number. Use a text column for text")
    if kind == "integer" and not number.is_integer():
        raise ValueError(f"{cell!r} is not a whole number. Use the format number or currency")
    return number


def check_formula(formula: str) -> None:
    """Excel wants to repair a whole workbook when one formula is broken."""
    if len(formula) > 8192:
        raise ValueError("the formula is too long")
    plain = re.sub('"[^"]*"', "", formula)
    if '"' in plain or plain.count("(") != plain.count(")") or plain.strip() == "=":
        raise ValueError(f"the formula {formula!r} is incomplete")
    if ";" in plain and "{" not in plain:
        raise ValueError(f"the formula {formula!r} needs commas between arguments, not semicolons")
    if FOREIGN.search(plain) or any(part in plain for part in ("[", "|", "://", "file:")):
        raise ValueError(f"the formula {formula!r} uses data from outside, which is not allowed")


class Workbook(Strict):
    """Makes an Excel workbook."""

    title: Annotated[Title, Field(description="Also the name of the file")]
    sheets: Annotated[list[Sheet], Field(min_length=1, max_length=20)]

    @model_validator(mode="after")
    def check(self):
        if len({sheet.name.lower() for sheet in self.sheets}) < len(self.sheets):
            raise ValueError("every sheet needs a name of its own")
        if sum(len(sheet.rows) * len(sheet.columns) for sheet in self.sheets) > MAX_CELLS:
            raise ValueError(f"more than {MAX_CELLS} cells")
        return self


# Documents


class Heading(Strict):
    # Not in a field of its own, where the grammar of llama.cpp would lose it.
    type: Literal["heading_1", "heading_2", "heading_3"]
    text: Title
    new_page: Annotated[bool, Field(description="Starts a new page")] = False

    @property
    def level(self) -> int:
        return int(self.type[-1])


class Paragraph(Strict):
    type: Literal["paragraph"]
    text: Annotated[LongText, Field(description=MARKED)]


class ItemList(Strict):
    type: Literal["bullets", "numbered"]
    items: Items


class Table(Strict):
    type: Literal["table"]
    header: Annotated[list[Text], Field(min_length=1, max_length=12)]
    rows: Annotated[
        list[list[LongText]],
        Field(description="One text for each column. **bold** and *italic* are possible."),
    ]

    @model_validator(mode="after")
    def check(self):
        check_table(self.header, self.rows)
        return self


# The grammar of llama.cpp for Gemma ignores the value of `type`. When the required fields of a kind
# are all required in another one too, other fields there can get lost. Optional fields come last.
Block = Annotated[Heading | Paragraph | ItemList | Table, Field(discriminator="type")]


class Document(Strict):
    """Makes a Word document."""

    title: Annotated[Title, Field(description="Stands above the text, and is the name of the file")]
    subtitle: Text | None = None
    blocks: Annotated[
        list[Block], Field(min_length=1, max_length=1000, description="The content, in order")
    ]

    @model_validator(mode="after")
    def check(self):
        tables = [block for block in self.blocks if isinstance(block, Table)]
        if sum(len(table.rows) * len(table.header) for table in tables) > MAX_CELLS // 5:
            raise ValueError(f"more than {MAX_CELLS // 5} cells in tables")
        return self


# Decks

SlideTitle = Annotated[Text, Field(min_length=1, max_length=100)]
Notes = Annotated[Text | None, Field(description="Only the speaker sees them")]


def lines(text: str, length: int) -> int:
    return max(1, -(-len(text) // length))


def check_fits(rows: Iterable[float]) -> None:
    needed = sum(rows)
    if needed > SLIDE_LINES:
        raise ValueError(
            f"too much text for one slide: it needs about {needed:.0f} lines, but {SLIDE_LINES} "
            "fit. Shorten it or split it into several slides"
        )


class TitleSlide(Strict):
    type: Literal["title"]
    title: SlideTitle
    subtitle: Annotated[Text, Field(max_length=200, description="Can be empty")]
    notes: Notes = None


class BulletSlide(Strict):
    type: Literal["bullets"]
    title: SlideTitle
    items: Items
    notes: Notes = None

    @model_validator(mode="after")
    def check(self):
        check_fits(lines(item.text, SLIDE_LINE) for item in self.items)
        return self


class ColumnSlide(Strict):
    type: Literal["columns"]
    title: SlideTitle
    left: Items
    right: Items
    notes: Notes = None

    @model_validator(mode="after")
    def check(self):
        for items in (self.left, self.right):
            check_fits(lines(item.text, COLUMN_LINE) for item in items)
        return self


class TableSlide(Strict):
    type: Literal["table"]
    title: SlideTitle
    header: Annotated[list[Text], Field(min_length=1, max_length=6)]
    rows: Annotated[list[list[Annotated[Text, Field(max_length=200)]]], Field(max_length=10)]
    notes: Notes = None

    @model_validator(mode="after")
    def check(self):
        check_table(self.header, self.rows)
        line = TABLE_LINE // len(self.header)
        rows = [self.header, *self.rows]
        # More lines in a row need less space than more rows.
        check_fits(1 + 0.65 * (max(lines(cell, line) for cell in row) - 1) for row in rows)
        return self


class Series(Strict):
    name: Text
    values: list[float]


class ChartSlide(Strict):
    type: Literal["chart"]
    title: SlideTitle
    kind: Annotated[
        Literal["column", "line", "pie"], Field(description="pie shows only one series")
    ]
    categories: Annotated[list[Text], Field(min_length=1, max_length=100)]
    series: Annotated[list[Series], Field(min_length=1, max_length=10)]
    notes: Notes = None

    @model_validator(mode="after")
    def check(self):
        if any(len(series.values) != len(self.categories) for series in self.series):
            raise ValueError("every series needs as many values as there are categories")
        if self.kind == "pie" and len(self.series) > 1:
            raise ValueError("a pie has only one series")
        return self


Slide = Annotated[
    TitleSlide | BulletSlide | ColumnSlide | TableSlide | ChartSlide, Field(discriminator="type")
]


class Deck(Strict):
    """Makes a PowerPoint presentation."""

    title: Annotated[Title, Field(description="The name of the file. It is on no slide")]
    slides: Annotated[
        list[Slide],
        Field(min_length=1, max_length=100, description="The first one should be a title"),
    ]
