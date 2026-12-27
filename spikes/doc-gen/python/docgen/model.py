"""What a model may ask for. Unknown fields are errors."""

from datetime import date
from typing import Annotated, Literal

from pydantic import BaseModel, ConfigDict, Field, model_validator


class Strict(BaseModel):
    model_config = ConfigDict(extra="forbid")


class Formula(Strict):
    """Text that starts with "=" stays text; only this is a formula."""

    formula: Annotated[str, Field(pattern="^=")]


class Column(Strict):
    header: str
    format: Literal["text", "integer", "currency", "percent", "date"] = "text"
    width: float = 12


class SheetChart(Strict):
    title: str
    categories: str
    series: Annotated[list[str], Field(min_length=1)]


class Sheet(Strict):
    name: Annotated[str, Field(min_length=1, max_length=31, pattern=r"^[^\[\]:*?/\\]+$")]
    columns: Annotated[list[Column], Field(min_length=1)]
    rows: list[list[Formula | float | str | None]]
    totals: list[str] = []
    chart: SheetChart | None = None

    def index(self, header: str) -> int:
        return [column.header for column in self.columns].index(header)

    @model_validator(mode="after")
    def check(self):
        headers = {column.header for column in self.columns}
        named = [*self.totals]
        if self.chart:
            named += [self.chart.categories, *self.chart.series]
        if missing := [name for name in named if name not in headers]:
            raise ValueError(f"no such columns: {missing}")
        for number, row in enumerate(self.rows, 1):
            if len(row) != len(self.columns):
                raise ValueError(f"row {number} has {len(row)} cells for {len(headers)} columns")
            for column, cell in zip(self.columns, row, strict=True):
                if column.format == "date" and isinstance(cell, str):
                    date.fromisoformat(cell)
        return self


class Workbook(Strict):
    title: str
    sheets: Annotated[list[Sheet], Field(min_length=1)]


class Run(Strict):
    text: str
    bold: bool = False
    italic: bool = False


class Heading(Strict):
    type: Literal["heading"]
    level: Annotated[int, Field(ge=1, le=3)]
    text: str


class Paragraph(Strict):
    type: Literal["paragraph"]
    runs: list[Run]


class ItemList(Strict):
    type: Literal["bullets", "numbered"]
    items: Annotated[list[str], Field(min_length=1)]


class Table(Strict):
    type: Literal["table"]
    header: Annotated[list[str], Field(min_length=1)]
    rows: list[list[str]]

    @model_validator(mode="after")
    def check(self):
        if any(len(row) != len(self.header) for row in self.rows):
            raise ValueError("every row needs as many cells as the header")
        return self


class Document(Strict):
    title: str
    subtitle: str | None = None
    blocks: list[Annotated[Heading | Paragraph | ItemList | Table, Field(discriminator="type")]]


class TitleSlide(Strict):
    type: Literal["title"]
    title: str
    subtitle: str | None = None


class Item(Strict):
    text: str
    level: Annotated[int, Field(ge=0, le=1)] = 0


class BulletSlide(Strict):
    type: Literal["bullets"]
    title: str
    items: Annotated[list[Item], Field(min_length=1)]
    notes: str | None = None


class Series(Strict):
    name: str
    values: list[float]


class ChartSlide(Strict):
    type: Literal["chart"]
    title: str
    kind: Literal["column", "line", "pie"]
    categories: Annotated[list[str], Field(min_length=1)]
    series: Annotated[list[Series], Field(min_length=1)]

    @model_validator(mode="after")
    def check(self):
        if any(len(series.values) != len(self.categories) for series in self.series):
            raise ValueError("every series needs as many values as there are categories")
        return self


class Deck(Strict):
    title: str
    slides: Annotated[
        list[Annotated[TitleSlide | BulletSlide | ChartSlide, Field(discriminator="type")]],
        Field(min_length=1),
    ]
