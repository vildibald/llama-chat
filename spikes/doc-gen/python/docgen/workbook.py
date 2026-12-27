from datetime import date
from io import BytesIO

import xlsxwriter

from .model import Formula, Sheet, Workbook

FORMATS = {
    "text": {},
    "integer": {"num_format": "#,##0"},
    "currency": {"num_format": "#,##0.00 [$€-41B]"},
    "percent": {"num_format": "0.0%"},
    "date": {"num_format": "yyyy-mm-dd"},
}
HEADER = {"bold": True, "font_color": "#FFFFFF", "bg_color": "#1F4E79", "border": 1}
# Without it the file claims that every result is 0, which LibreOffice believes.
UNKNOWN = ""
TOTAL = {"bold": True, "top": 1, "bg_color": "#DDEBF7"}


def render(source: Workbook) -> bytes:
    buffer = BytesIO()
    with xlsxwriter.Workbook(buffer, {"in_memory": True}) as book:
        book.set_properties({"title": source.title})
        for sheet in source.sheets:
            write_sheet(book, sheet)
    return buffer.getvalue()


def write_sheet(book: xlsxwriter.Workbook, source: Sheet) -> None:
    sheet = book.add_worksheet(source.name)
    header = book.add_format(HEADER)
    last = len(source.rows)
    for x, column in enumerate(source.columns):
        style = book.add_format(FORMATS[column.format])
        sheet.set_column(x, x, column.width)
        sheet.write_string(0, x, column.header, header)
        for y, row in enumerate(source.rows, 1):
            match row[x]:
                case Formula(formula=formula):
                    sheet.write_formula(y, x, formula, style, UNKNOWN)
                case str(text) if column.format == "date":
                    sheet.write_datetime(y, x, date.fromisoformat(text), style)
                case str(text):
                    sheet.write_string(y, x, text, style)
                case None:
                    sheet.write_blank(y, x, None, style)
                case number:
                    sheet.write_number(y, x, number, style)
        if source.totals:
            total = book.add_format(FORMATS[column.format] | TOTAL)
            if column.header in source.totals:
                letter = xlsxwriter.utility.xl_col_to_name(x)
                sheet.write_formula(
                    last + 1, x, f"=SUM({letter}2:{letter}{last + 1})", total, UNKNOWN
                )
            else:
                sheet.write_blank(last + 1, x, None, total)
    sheet.freeze_panes(1, 0)
    sheet.autofilter(0, 0, last, len(source.columns) - 1)
    sheet.fit_to_pages(1, 0)
    if source.chart:
        chart = book.add_chart({"type": "column"})
        categories = source.index(source.chart.categories)
        for name in source.chart.series:
            x = source.index(name)
            chart.add_series(
                {
                    "name": [source.name, 0, x],
                    "categories": [source.name, 1, categories, last, categories],
                    "values": [source.name, 1, x, last, x],
                }
            )
        chart.set_title({"name": source.chart.title})
        sheet.insert_chart(last + 3, 0, chart)
