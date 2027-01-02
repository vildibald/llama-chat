from datetime import date
from io import BytesIO

import xlsxwriter

from .model import Column, Sheet, Workbook, is_formula
from .text import count
from .times import parse

ACCENT = "#1F4E79"
SERIES = [ACCENT, "#C55A11", "#5B8C5A", "#8064A2", "#BF9000", "#7F7F7F"]
SYMBOLS = {"EUR": "€", "USD": "$", "GBP": "£", "CZK": "Kč", "PLN": "zł"}
FORMATS = {
    "text": {"text_wrap": True},
    "number": {"num_format": "#,##0.00"},
    "integer": {"num_format": "#,##0"},
    "percent": {"num_format": "0.0%"},
    "date": {"num_format": "yyyy-mm-dd", "align": "left"},
    "time": {"num_format": "hh:mm"},
    "duration": {"num_format": "[hh]:mm"},
}
HEADER = {"bold": True, "font_color": "#FFFFFF", "bg_color": ACCENT}
TOTAL = {"bold": True, "top": 1, "bg_color": "#DDEBF7"}
# Without it the file claims that every result is 0, which LibreOffice believes.
UNKNOWN = ""


def render(source: Workbook) -> bytes:
    buffer = BytesIO()
    options = {"in_memory": True, "use_future_functions": True}
    with xlsxwriter.Workbook(buffer, options) as book:
        book.set_properties({"title": source.title})
        for sheet in source.sheets:
            write_sheet(book, sheet)
    return buffer.getvalue()


def style(column: Column) -> dict:
    own = {"num_format": column.number_format} if column.number_format else {}
    return usual_style(column) | own


def usual_style(column: Column) -> dict:
    if column.format == "currency":
        symbol = SYMBOLS.get(column.currency, column.currency)
        return {"num_format": f"#,##0.00 [${symbol}]", "valign": "top"}
    return FORMATS[column.format] | {"valign": "top"}


def width(source: Sheet, x: int) -> float:
    """Wide enough for the content. Long text goes on in the next line."""
    if source.columns[x].format == "text":
        cells = [str(row[x] or "") for row in source.rows]
        content = max((len(line) for cell in cells for line in cell.splitlines()), default=0)
    else:
        content = 14
    # The header has a button for the filter.
    return min(max(content + 2, len(source.columns[x].header) + 5, 8), 50)


def write_sheet(book: xlsxwriter.Workbook, source: Sheet) -> None:
    sheet = book.add_worksheet(source.name)
    header = book.add_format(HEADER)
    last = len(source.rows)
    for x, column in enumerate(source.columns):
        cells = book.add_format(style(column))
        sheet.set_column(x, x, width(source, x))
        sheet.write_string(0, x, column.header, header)
        for y, row in enumerate(source.rows, 1):
            match row[x]:
                case None:
                    pass
                case str(text) if is_formula(column.format, text):
                    sheet.write_formula(y, x, text, cells, UNKNOWN)
                case str(text) if column.format == "date":
                    sheet.write_datetime(y, x, date.fromisoformat(text), cells)
                case str(text) if column.format in ("time", "duration"):
                    sheet.write_number(y, x, parse(text), cells)
                case str(text):
                    sheet.write_string(y, x, text, cells)
                case number:
                    sheet.write_number(y, x, number, cells)
        if source.totals and source.rows:
            total = book.add_format(style(column) | TOTAL)
            if column.header in source.totals:
                letter = xlsxwriter.utility.xl_col_to_name(x)
                formula = f"=SUM({letter}2:{letter}{last + 1})"
                sheet.write_formula(last + 1, x, formula, total, UNKNOWN)
            else:
                sheet.write_blank(last + 1, x, None, total)
    sheet.freeze_panes(1, 0)
    sheet.autofilter(0, 0, last, len(source.columns) - 1)
    sheet.set_landscape()
    sheet.set_paper(9)
    sheet.fit_to_pages(1, 0)
    sheet.repeat_rows(0)
    if source.chart:
        add_chart(book, sheet, source)


def add_chart(book: xlsxwriter.Workbook, sheet, source: Sheet) -> None:
    last = len(source.rows)
    chart = book.add_chart({"type": source.chart.kind})
    categories = source.index(source.chart.categories)
    is_pie = source.chart.kind == "pie"
    for number, name in enumerate(source.chart.series):
        x = source.index(name)
        color = SERIES[number % len(SERIES)]
        look = {"line": {"color": color}} if source.chart.kind == "line" else {}
        if is_pie:
            colors = [{"fill": {"color": SERIES[i % len(SERIES)]}} for i in range(last)]
            labels = {"percentage": True, "font": {"color": "#FFFFFF", "size": 11}}
            look = {"points": colors, "data_labels": labels}
        elif source.chart.kind == "column":
            look = {"fill": {"color": color}}
        chart.add_series(
            {
                "name": [source.name, 0, x],
                "categories": [source.name, 1, categories, last, categories],
                "values": [source.name, 1, x, last, x],
                **look,
            }
        )
    chart.set_title({"name": source.chart.title, "name_font": {"size": 14}})
    chart.set_legend({"position": "bottom"})
    chart.set_size({"width": 640, "height": 360})
    sheet.insert_chart(last + 3, 0, chart)


def outline(source: Workbook) -> list[str]:
    lines = []
    for sheet in source.sheets:
        lines.append(f"Sheet {sheet.name!r}, {count(len(sheet.rows), 'row')}:")
        lines.append("  Columns: " + ", ".join(column.header for column in sheet.columns))
        formulas = sum(
            is_formula(column.format, cell)
            for row in sheet.rows
            for column, cell in zip(sheet.columns, row, strict=True)
        )
        if formulas:
            lines.append(f"  {count(formulas, 'formula')}")
        if sheet.totals and sheet.rows:
            lines.append(f"  Sums in row {len(sheet.rows) + 2}: " + ", ".join(sheet.totals))
        if sheet.chart:
            lines.append(f"  Chart ({sheet.chart.kind}): {sheet.chart.title}")
    return lines
