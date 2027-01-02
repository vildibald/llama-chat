"""What a model may ask to change in a file. As in `model`, the descriptions are for it to read."""

import re
from typing import Annotated, Literal

from pydantic import Field, model_validator

from .model import (
    Block,
    Cell,
    Items,
    LongText,
    Sheet,
    Slide,
    Strict,
    Text,
    check_formula,
)

MAX_EDITS = 200
MAX_ROW = 1_048_576
# Their results fill more cells than the one with the formula, which needs more than a formula.
SPILLS = re.compile(
    r"\b(FILTER|SORT|SORTBY|UNIQUE|SEQUENCE|RANDARRAY|LAMBDA|[VH]STACK|TOCOL|TOROW|WRAPCOLS"
    r"|WRAPROWS|TAKE|DROP|CHOOSECOLS|CHOOSEROWS|EXPAND|TEXTSPLIT|MAKEARRAY|BYROW|BYCOL|MAP|SCAN)"
    r"\s*\(",
    re.IGNORECASE,
)
# Stands for the number of a new row in its formulas.
ROW = "{row}"

Needle = Annotated[Text, Field(min_length=1, max_length=2000)]
SheetName = Annotated[Text, Field(min_length=1, max_length=31)]
NewName = Annotated[Text, Field(min_length=1, max_length=31, pattern=r"^[^\[\]:*?/\\]+$")]
RowNumber = Annotated[int, Field(ge=1, le=MAX_ROW)]


def check_value(value: Cell) -> None:
    if not isinstance(value, str):
        return
    if value.startswith("="):
        check_formula(value.replace(ROW, "1"))
        if SPILLS.search(re.sub('"[^"]*"', "", value)):
            raise ValueError(f"{value!r} has more than one result, which cannot be added here")
    elif len(value) > 32_767:
        raise ValueError("a cell holds at most 32767 characters")


class Changes(Strict):
    new_name: Annotated[
        Text | None,
        Field(
            max_length=200,
            description="A name for the new file, such as 'Hours June'. Without it, the name stays",
        ),
    ] = None


# Workbooks


class CellValue(Strict):
    cell: Annotated[str, Field(pattern=r"^[A-Z]{1,3}[1-9][0-9]{0,6}$", description="Such as B4")]
    value: Annotated[
        Cell,
        Field(
            description='A number, a text, a formula such as "=B2*C2", a date as YYYY-MM-DD, a '
            "time as 8:30, or null to empty the cell. Dates and times need a cell with such a "
            "format"
        ),
    ]
    like: Annotated[
        str | None,
        Field(
            pattern=r"^[A-Z]{1,3}[1-9][0-9]{0,6}$",
            description="A cell of the same sheet whose look and number format it gets. Without "
            "it, a cell keeps its own look",
        ),
    ] = None

    @model_validator(mode="after")
    def check(self):
        check_value(self.value)
        if isinstance(self.value, str) and ROW in self.value and self.value.startswith("="):
            raise ValueError("{row} only works in new_rows")
        return self


class SetCells(Strict):
    type: Literal["set_cells"]
    sheet: SheetName
    cells: Annotated[list[CellValue], Field(min_length=1, max_length=5000)]


class AddRows(Strict):
    type: Literal["add_rows"]
    sheet: SheetName
    after_row: Annotated[
        int,
        Field(ge=0, lt=MAX_ROW, description="The new rows come below this one and look like it"),
    ]
    new_rows: Annotated[
        list[Annotated[list[Cell], Field(min_length=1, max_length=200)]],
        Field(
            min_length=1,
            max_length=5000,
            description="Values from column A on, with null for empty cells. In a formula, {row} "
            'is the number of the new row: "=B{row}*C{row}"',
        ),
    ]

    @model_validator(mode="after")
    def check(self):
        for number, row in enumerate(self.new_rows, 1):
            for value in row:
                try:
                    check_value(value)
                except ValueError as error:
                    raise ValueError(f"new row {number}: {error}") from None
        return self


class DeleteRows(Strict):
    type: Literal["delete_rows"]
    sheet: SheetName
    first_row: RowNumber
    last_row: RowNumber

    @model_validator(mode="after")
    def check(self):
        if self.last_row < self.first_row:
            raise ValueError("last_row is before first_row")
        return self


class AddSheet(Strict):
    type: Literal["add_sheet"]
    new_sheet: Sheet


class RenameSheet(Strict):
    type: Literal["rename_sheet"]
    sheet: SheetName
    new_name: NewName

    @model_validator(mode="after")
    def check(self):
        name = self.new_name
        if name.startswith("'") or name.endswith("'") or name.lower() == "history":
            raise ValueError(f"Excel does not allow the name {name!r}")
        return self


class DeleteSheet(Strict):
    type: Literal["delete_sheet"]
    deleted_sheet: SheetName


class WorkbookChanges(Changes):
    """Changes an Excel workbook."""

    edits: Annotated[
        list[
            Annotated[
                SetCells | AddRows | DeleteRows | AddSheet | RenameSheet | DeleteSheet,
                Field(discriminator="type"),
            ]
        ],
        Field(
            min_length=1,
            max_length=MAX_EDITS,
            description="All rows, cells and names of sheets are those of the file as it is now, "
            "also after an edit that moves rows",
        ),
    ]


# Documents

QUOTED = "the beginning is enough if nothing else begins like it"


class ReplaceText(Strict):
    type: Literal["replace_text"]
    find: Annotated[Needle, Field(description="Exactly as in the document, within one paragraph")]
    replace: Annotated[LongText, Field(description="Plain text. It looks like the old one")]
    everywhere: Annotated[
        bool,
        Field(
            description="true: every place, also in headers, footers and notes. false: the only "
            "place in the text"
        ),
    ]


class RewriteParagraph(Strict):
    type: Literal["rewrite_paragraph"]
    paragraph: Annotated[Needle, Field(description=f"The old text; {QUOTED}")]
    new_text: Annotated[
        LongText,
        Field(min_length=1, description="The whole text. **bold** and *italic* are possible"),
    ]


class InsertBlocks(Strict):
    type: Literal["insert_blocks"]
    after: Annotated[
        Needle | None,
        Field(
            description=f"The text of the paragraph before them; {QUOTED}. For a place below a "
            "table, one of its rows. null: at the end"
        ),
    ]
    blocks: Annotated[list[Block], Field(min_length=1, max_length=200)]


class DeleteBlocks(Strict):
    type: Literal["delete_blocks"]
    first: Annotated[
        Needle, Field(description=f"The text of the first paragraph that goes; {QUOTED}")
    ]
    last: Annotated[
        Needle,
        Field(description="That of the last one, which can be the same. Tables between them go"),
    ]


class SetTableRow(Strict):
    type: Literal["set_table_row"]
    row: Annotated[Needle, Field(description=f"The old row, such as 'Eva | 12'; {QUOTED}")]
    cells: Annotated[list[LongText], Field(min_length=1, description="All cells of the row")]


class AddTableRows(Strict):
    type: Literal["add_table_rows"]
    after_row: Annotated[Needle, Field(description=f"The row above, such as 'Eva | 12'; {QUOTED}")]
    rows: Annotated[
        list[Annotated[list[LongText], Field(min_length=1)]], Field(min_length=1, max_length=500)
    ]


class DeleteTableRow(Strict):
    type: Literal["delete_table_row"]
    deleted_row: Annotated[Needle, Field(description=f"Such as 'Eva | 12'; {QUOTED}")]


class DocumentChanges(Changes):
    """Changes a Word document."""

    edits: Annotated[
        list[
            Annotated[
                ReplaceText
                | RewriteParagraph
                | InsertBlocks
                | DeleteBlocks
                | SetTableRow
                | AddTableRows
                | DeleteTableRow,
                Field(discriminator="type"),
            ]
        ],
        Field(min_length=1, max_length=MAX_EDITS, description="They run in this order"),
    ]


# Decks

SlideNumber = Annotated[int, Field(ge=1)]


class ReplaceOnSlides(Strict):
    type: Literal["replace_text"]
    only_slide: Annotated[
        SlideNumber | None,
        Field(description="null: every place in the deck. A number: the only place on that slide"),
    ]
    find: Annotated[Needle, Field(description="Exactly as on the slide, within one line")]
    replace: Annotated[LongText, Field(description="Plain text. It looks like the old one")]


class SetItems(Strict):
    type: Literal["set_items"]
    slide: SlideNumber
    old_text: Annotated[
        Needle, Field(description="The first line of the text box whose whole text is replaced")
    ]
    items: Items


class SetNotes(Strict):
    type: Literal["set_notes"]
    slide: SlideNumber
    notes: Annotated[LongText, Field(description="All notes for the speaker. Can be empty")]


class SetSlideRow(Strict):
    type: Literal["set_table_row"]
    slide: SlideNumber
    row: Annotated[Needle, Field(description=f"The old row, such as 'Eva | 12'; {QUOTED}")]
    cells: Annotated[list[LongText], Field(min_length=1, description="All cells of the row")]


class AddSlideRows(Strict):
    type: Literal["add_table_rows"]
    slide: SlideNumber
    after_row: Annotated[Needle, Field(description=f"The row above, such as 'Eva | 12'; {QUOTED}")]
    rows: Annotated[
        list[Annotated[list[LongText], Field(min_length=1)]], Field(min_length=1, max_length=50)
    ]


class DeleteSlideRow(Strict):
    type: Literal["delete_table_row"]
    slide: SlideNumber
    deleted_row: Annotated[Needle, Field(description=f"Such as 'Eva | 12'; {QUOTED}")]


class NewSeries(Strict):
    name: Text
    values: list[float | None]


class SetChart(Strict):
    type: Literal["set_chart"]
    slide: SlideNumber
    categories: Annotated[list[Text], Field(min_length=1, max_length=1000)]
    series: Annotated[
        list[NewSeries], Field(min_length=1, max_length=50, description="All of the chart")
    ]

    @model_validator(mode="after")
    def check(self):
        if any(len(series.values) != len(self.categories) for series in self.series):
            raise ValueError("every series needs as many values as there are categories")
        return self


class AddSlide(Strict):
    type: Literal["add_slide"]
    after_slide: Annotated[int, Field(ge=0, description="0: at the beginning")]
    new_slide: Slide


class MoveSlide(Strict):
    type: Literal["move_slide"]
    moved_slide: SlideNumber
    after_slide: Annotated[int, Field(ge=0, description="0: to the beginning")]


class DeleteSlide(Strict):
    type: Literal["delete_slide"]
    deleted_slide: SlideNumber


class DeckChanges(Changes):
    """Changes a PowerPoint presentation."""

    edits: Annotated[
        list[
            Annotated[
                ReplaceOnSlides
                | SetItems
                | SetNotes
                | SetSlideRow
                | AddSlideRows
                | DeleteSlideRow
                | SetChart
                | AddSlide
                | MoveSlide
                | DeleteSlide,
                Field(discriminator="type"),
            ]
        ],
        Field(
            min_length=1,
            max_length=MAX_EDITS,
            description="All numbers of slides are those of the file as it is now",
        ),
    ]
