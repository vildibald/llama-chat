from io import BytesIO

import xlsxwriter


def timesheet(**options) -> bytes:
    """Hours with the format [hh]:mm, a row that is still empty, and a column that is all of it."""
    out = BytesIO()
    with xlsxwriter.Workbook(out, options) as book:
        sheet = book.add_worksheet("May")
        day, time, hours = (
            book.add_format({"num_format": code}) for code in ("dd.mm.yyyy", "hh:mm", "[hh]:mm")
        )
        sheet.write_row(0, 0, ["Day", "From", "Hours"])
        for row, worked in enumerate([7 + 20 / 60, 30, 8.5 + 15 / 3600], 1):
            sheet.write_number(row, 0, 46142 + row, day)
            sheet.write_number(row, 1, 8 / 24, time)
            sheet.write_number(row, 2, worked / 24, hours)
        sheet.write_blank(4, 2, None, hours)
        sheet.write_formula(5, 2, "=SUM(C2:C5)", hours, (45 + 50 / 60) / 24)
        sheet.set_column(3, 3, 10, hours)
    return out.getvalue()
