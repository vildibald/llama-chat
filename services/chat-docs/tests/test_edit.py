import base64
import datetime
import io
import json
import re
import unittest
import warnings
import zipfile
from pathlib import Path

import docx
import openpyxl
import pptx
import xlsxwriter
from docx.shared import Inches
from PIL import Image
from pptx.util import Inches as SlideInches

from chat_docs import edit, read, times
from chat_docs.edit_workbook import check_rows
from chat_docs.matching import NotPossible
from chat_docs.references import Move, renamed
from chat_docs.tools import Refused

from .samples import timesheet

SAMPLES = Path(__file__).parents[1] / "samples"
EDITORS = {editor.suffix: editor for editor in edit.EDITORS}


def picture() -> io.BytesIO:
    out = io.BytesIO()
    Image.new("RGB", (40, 30), "red").save(out, "PNG")
    out.seek(0)
    return out


def sample(suffix: str) -> bytes:
    return (SAMPLES / f"sample.{suffix}").read_bytes()


def parts(content: bytes) -> dict[str, bytes]:
    with zipfile.ZipFile(io.BytesIO(content)) as archive:
        return {name: archive.read(name) for name in archive.namelist()}


def replaced(content: bytes, part: str, old: str, new: str) -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as target:
        for name, value in parts(content).items():
            if name == part:
                assert old in value.decode(), old
                value = value.decode().replace(old, new).encode()
            target.writestr(name, value)
    return out.getvalue()


def workbook() -> bytes:
    """With much that libraries lose."""
    out = io.BytesIO()
    with xlsxwriter.Workbook(out) as book:
        sheet, other = book.add_worksheet("My data"), book.add_worksheet("Other")
        bold, money = book.add_format({"bold": True}), book.add_format({"num_format": "0.00 €"})
        day = book.add_format({"num_format": "d.m.yyyy"})
        sheet.write_row(0, 0, ["Day", "Name", "Price", "Double"], bold)
        for row, name in enumerate(["Ann", "Bob", "Cid"], 1):
            sheet.write_number(row, 0, 46000 + row, day)
            sheet.write_string(row, 1, name)
            sheet.write_number(row, 2, 10 * row, money)
            sheet.write_formula(row, 3, f"=C{row + 1}*2", money, 20 * row)
        sheet.write_string(4, 1, "Sum", bold)
        sheet.write_formula(4, 2, "=SUM(C2:C4)", money, 60)
        sheet.merge_range("A8:B8", "Joined")
        sheet.conditional_format("C2:C4", {"type": "data_bar", "data_bar_2010": True})
        sheet.data_validation("B2:B4", {"validate": "list", "source": "=Other!$A$1:$A$3"})
        sheet.add_sparkline("E2", {"range": "'My data'!C2:C4"})
        sheet.insert_textbox("F2", "A note")
        sheet.insert_image("F8", "red.png", {"image_data": picture()})
        sheet.write_comment("B4", "Ask him")
        sheet.write_url("A10", "internal:'My data'!B3", string="There")
        chart = book.add_chart({"type": "line"})
        chart.add_series({"values": "='My data'!$C$2:$C$4", "trendline": {"type": "linear"}})
        other.insert_chart("D2", chart)
        for row in range(3):
            other.write_string(row, 0, "secret" if row else "open")
        other.write_formula("B1", "='My data'!C5+SUM('My data'!C2:C4)", None, 120)
        other.add_table("A11:B13", {"name": "Stock", "columns": [{"header": "x"}, {"header": "y"}]})
        book.define_name("Prices", "='My data'!$C$2:$C$4")
    return out.getvalue()


class EditTest(unittest.TestCase):
    def change(self, suffix: str, content: bytes, *edits: dict):
        file = {"name": "Môj súbor.x", "content": base64.b64encode(content).decode()}
        return edit.run(EDITORS[suffix], {"file": file, "edits": list(edits)})

    def refused(self, suffix: str, content: bytes, *edits: dict) -> str:
        with self.assertRaises(Refused) as caught:
            self.change(suffix, content, *edits)
        return str(caught.exception)


class ToolsTest(EditTest):
    def test_schemas_are_plain(self):
        for editor in EDITORS.values():
            schema = editor.schema()
            text = json.dumps(schema)
            self.assertNotIn("discriminator", text)
            self.assertIn('"additionalProperties": false', text)
            self.assertEqual(schema["required"], ["file", "edits"])
            editor.model.model_validate_json(editor.example())

    def test_kinds_differ_in_required_fields(self):
        """See `Block` in the model."""
        for editor in EDITORS.values():
            one_of = editor.schema()["properties"]["edits"]["items"]["oneOf"]
            names = [one["$ref"].rpartition("/")[2] for one in one_of]
            needed = [set(editor.schema()["$defs"][name]["required"]) for name in names]
            self.assertFalse([(a, b) for a in needed for b in needed if a < b])

    def test_refuses_other_files(self):
        nothing = {"type": "delete_slide", "deleted_slide": 1}
        self.assertIn("use the tool edit_docx", self.refused("pptx", sample("docx"), nothing))
        self.assertIn("Only .xlsx", self.refused("pptx", b"%PDF-1.4", nothing))
        self.assertIn("damaged", self.refused("pptx", b"PK\x03\x04", nothing))
        kind = "presentationml.presentation.main"
        types = "[Content_Types].xml"
        template = replaced(sample("pptx"), types, kind, "presentationml.template.main")
        self.assertIn("no normal .pptx file", self.refused("pptx", template, nothing))
        for part, reason in [("ppt/vbaProject.bin", "macros"), ("_xmlsignatures/a", "signature")]:
            out = io.BytesIO(sample("pptx"))
            with zipfile.ZipFile(out, "a") as archive:
                archive.writestr(part, b"")
            self.assertIn(reason, self.refused("pptx", out.getvalue(), nothing))
        for file in [None, 1, {"name": "a"}, {"name": "a", "content": "?"}]:
            with self.assertRaises(Refused):
                edit.run(EDITORS["pptx"], {"file": file, "edits": [nothing]})

    def test_says_where_the_arguments_are_wrong(self):
        blocks = [{"type": "table", "header": ["a"], "rows": [["a", "b"]]}]
        wrong = {"type": "insert_blocks", "after": None, "blocks": blocks}
        message = self.refused("docx", sample("docx"), wrong)
        self.assertIn("- edits[0].blocks[0]: row 1 has 2 cells", message)
        self.assertIn('"type": "add_table_rows"', message)


class WorkbookTest(EditTest):
    def open(self, file):
        with warnings.catch_warnings():
            # It does not know everything that stays in the file.
            warnings.simplefilter("ignore")
            return openpyxl.load_workbook(io.BytesIO(file.content))

    def set(self, sheet: str, **cells) -> dict:
        cells = [{"cell": cell, "value": value} for cell, value in cells.items()]
        return {"type": "set_cells", "sheet": sheet, "cells": cells}

    def add(self, after: int, *rows: list) -> dict:
        return {"type": "add_rows", "sheet": "My data", "after_row": after, "new_rows": [*rows]}

    def delete(self, first: int, last: int, sheet: str = "My data") -> dict:
        return {"type": "delete_rows", "sheet": sheet, "first_row": first, "last_row": last}

    def test_sets_cells_and_keeps_the_rest(self):
        content = workbook()
        change = self.set("my data", A2="2026-05-04", B2="Eva", C3="12.5", D3=None, C9="=C2*2")
        file = self.change("xlsx", content, change)
        self.assertEqual(file.name, "Môj súbor.xlsx")
        self.assertIn("B2: 'Ann' → 'Eva'; C3: 20 → 12.5; D3: =C3*2 → empty", file.outline)
        sheet = self.open(file)["My data"]
        self.assertEqual(sheet["A2"].value.date().isoformat(), "2026-05-04")
        self.assertEqual((sheet["C3"].value, sheet["C3"].number_format), (12.5, "0.00 €"))
        self.assertEqual((sheet["D3"].value, sheet["C9"].value), (None, "=C2*2"))
        old, new = parts(content), parts(file.content)
        touched = {name for name in old if old[name] != new.get(name)}
        allowed = {"xl/workbook.xml", "xl/sharedStrings.xml", "[Content_Types].xml"}
        allowed |= {"xl/worksheets/sheet1.xml", "xl/worksheets/sheet2.xml", "xl/styles.xml"}
        self.assertLessEqual(touched, allowed)
        for mark in (b"sparkline", b"x14:dataBar", b"dataValidation", b"legacyDrawing"):
            self.assertIn(mark, new["xl/worksheets/sheet1.xml"])
        # Old results would be wrong.
        self.assertNotIn(b"<v>120</v>", new["xl/worksheets/sheet2.xml"])
        self.assertIn(b'fullCalcOnLoad="1"', new["xl/workbook.xml"])
        # Not even in the list of texts.
        self.assertNotIn(b"Ann", new["xl/sharedStrings.xml"])

    def test_new_cells_look_like_their_neighbours(self):
        cells = [{"cell": "E1", "value": "New"}, {"cell": "E3", "value": 5}]
        cells.append({"cell": "E4", "value": 5, "like": "C4"})
        change = {"type": "set_cells", "sheet": "My data", "cells": cells}
        sheet = self.open(self.change("xlsx", workbook(), change))["My data"]
        self.assertTrue(sheet["E1"].font.bold)
        self.assertEqual(sheet["E3"].number_format, "General")
        self.assertEqual(sheet["E4"].number_format, "0.00 €")

    def test_times_stay_times(self):
        cells = {"A2": "2026-06-01", "B2": "08:30", "C2": "30:15", "C5": "7:59:30", "D2": "1:00"}
        made = self.change("xlsx", timesheet(), self.set("May", **cells, E2="8:30"))
        self.assertIn("B2: 8:00 → 8:30; C2: 7:20 → 30:15; C5: empty → 7:59:30", made.outline)
        sheet = self.open(made)["May"]
        self.assertEqual(sheet["C2"].value, datetime.timedelta(hours=30, minutes=15))
        self.assertEqual(sheet["B2"].value, datetime.time(8, 30))
        self.assertEqual(sheet["A2"].value, datetime.datetime(2026, 6, 1))
        # The last one was not in the file, but its column has a format.
        for cell in ("C2", "C5", "D2"):
            self.assertEqual(sheet[cell].number_format, "[hh]:mm")
        self.assertEqual(sheet["E2"].value, "8:30")
        rows = [["2026-05-04", "9:00", "6:00", "2:00"]]
        new = {"type": "add_rows", "sheet": "May", "after_row": 4, "new_rows": rows}
        text = read.extract(self.change("xlsx", timesheet(), new).content)
        self.assertIn("\n5 | 2026-05-04 | 9:00 | 6:00 | 2:00\n", text)
        self.assertIn("C2:C7 [hh]:mm", text)

    def test_a_day_with_a_time(self):
        out = io.BytesIO()
        for is_mac in (False, True):
            with xlsxwriter.Workbook(out, {"date_1904": is_mac}) as book:
                look = book.add_format({"num_format": "d.m.yyyy h:mm"})
                book.add_worksheet("A").write_number("A1", 40000, look)
            made = self.change("xlsx", out.getvalue(), self.set("A", A1="2026-05-01 08:30"))
            self.assertIn("1 | 2026-05-01 8:30\n", read.extract(made.content))
            self.refused("xlsx", out.getvalue(), self.set("A", A1="2026-02-30 08:30"))

    def test_a_new_sheet_with_times(self):
        columns = [{"header": "Day", "format": "date", "number_format": "dd.mm.yyyy"}]
        columns += [{"header": "From", "format": "time"}, {"header": "Hours", "format": "duration"}]
        rows = [["2026-06-01", "8:00", "7:30"], ["2026-06-02", "9:00", "30:00"]]
        sheet = {"name": "June", "columns": columns, "rows": rows, "totals": ["Hours"]}
        made = self.change("xlsx", timesheet(), {"type": "add_sheet", "new_sheet": sheet})
        text = read.extract(made.content).partition('"June"')[2]
        self.assertIn("A2:A4 dd.mm.yyyy; B2:B4 hh:mm; C2:C4 [hh]:mm", text)
        self.assertIn("3 | 2026-06-02 | 9:00 | 30:00\n4 |  |  | =SUM(C2:C3)", text)
        for column, value, reason in [
            ({"format": "time"}, "24:00", "'24:00' is not a time"),
            ({"format": "duration"}, 7.5, "7.5 is not a duration"),
            ({"format": "number", "number_format": '0 "h'}, 1, "is incomplete"),
            ({"format": "number", "number_format": "[h:mm"}, 1, "is incomplete"),
            ({"format": "number", "number_format": "0 kg"}, 1, "needs quotes"),
            ({"format": "number", "number_format": "0;0;0;0;0"}, 1, "more than four"),
        ]:
            sheet = {"name": "x", "columns": [{"header": "a", **column}], "rows": [[value]]}
            edit = {"type": "add_sheet", "new_sheet": sheet}
            self.assertIn(reason, self.refused("xlsx", timesheet(), edit))

    def test_formats_that_are_right(self):
        for code in ['0.00 "kg"', "[Red]-0.0;0", "[$-41B]d. mmm yyyy", "[h]:mm:ss", "h:mm AM/PM"]:
            times.check_code(code)
            self.assertEqual(times.is_time(code), "h" in code)
        self.assertEqual(times.show(-0.25), "-6:00")
        self.assertFalse(times.is_time('0 "hours"'))

    def test_a_new_name(self):
        file = {"name": "Hours May.xlsx", "content": base64.b64encode(timesheet()).decode()}
        arguments = {"file": file, "edits": [self.set("May", B2="9:00")]}
        for name, expected in [
            ("Hours June", "Hours June"),
            ("a/b.xlsx", "a b"),
            (None, "Hours May"),
        ]:
            made = edit.run(EDITORS["xlsx"], {**arguments, "new_name": name})
            self.assertEqual(made.name, f"{expected}.xlsx")

    def test_new_rows_move_everything_below(self):
        rows = [["2026-06-01", "Dan", 40, "=C{row}*2"], [None, "Eve", 50, '=C{row}*2&"{row}"']]
        file = self.change("xlsx", workbook(), self.add(4, *rows), self.add(1, [None, "Zoe", 5]))
        book = self.open(file)
        sheet, other = book["My data"], book["Other"]
        names = [sheet.cell(row, 2).value for row in range(1, 9)]
        self.assertEqual(names, ["Name", "Zoe", "Ann", "Bob", "Cid", "Dan", "Eve", "Sum"])
        # The sum has the new rows, and the formulas follow their cells.
        self.assertEqual(sheet["C8"].value, "=SUM(C3:C7)")
        self.assertEqual([sheet["D5"].value, sheet["D6"].value], ["=C5*2", "=C6*2"])
        self.assertEqual(other["B1"].value, "='My data'!C8+SUM('My data'!C3:C7)")
        self.assertEqual(sheet["A6"].value.date().isoformat(), "2026-06-01")
        self.assertEqual(sheet["C2"].number_format, "0.00 €")
        self.assertFalse(sheet["B2"].font.bold)
        self.assertEqual(book.defined_names["Prices"].attr_text, "'My data'!$C$3:$C$7")
        self.assertEqual([str(area) for area in sheet.merged_cells.ranges], ["A11:B11"])
        self.assertEqual(str(sheet.data_validations.dataValidation[0].sqref), "B3:B7")
        self.assertEqual(sheet["B5"].comment.text, "Ask him")
        new = {name: value.decode("latin-1") for name, value in parts(file.content).items()}
        self.assertIn("'My data'!$C$3:$C$7", new["xl/charts/chart1.xml"])
        self.assertIn("trendline", new["xl/charts/chart1.xml"])
        first = new["xl/worksheets/sheet1.xml"]
        self.assertIn("<xm:f>'My data'!C3:C7</xm:f><xm:sqref>E3</xm:sqref>", first)
        self.assertIn("<xm:sqref>C3:C7</xm:sqref>", first)
        self.assertIn("location=\"'My data'!B4\"", first)
        drawing = new["xl/drawings/drawing1.xml"]
        self.assertIn("A note", drawing)
        self.assertEqual(re.findall(r"<xdr:from>.*?<xdr:row>(\d+)", drawing), ["10", "2"])

    def test_deletes_rows(self):
        file = self.change("xlsx", workbook(), self.delete(3, 3), self.set("My data", C2=7))
        book = self.open(file)
        sheet = book["My data"]
        self.assertEqual(
            [sheet.cell(row, 2).value for row in range(1, 5)][1:], ["Ann", "Cid", "Sum"]
        )
        self.assertEqual((sheet["C4"].value, sheet["D3"].value), ("=SUM(C2:C3)", "=C3*2"))
        self.assertNotIn("Bob", parts(file.content)["xl/sharedStrings.xml"].decode())
        file = self.change("xlsx", workbook(), self.delete(5, 5))
        self.assertIn("row 5 deleted. 1 reference to them: #REF! now", file.outline)
        value = self.open(file)["Other"]["B1"].value
        self.assertEqual(value, "='My data'!#REF!+SUM('My data'!C2:C4)")
        # New rows instead of old ones.
        file = self.change("xlsx", workbook(), self.add(1, [None, "New", 1]), self.delete(2, 3))
        sheet = self.open(file)["My data"]
        self.assertEqual([sheet["B2"].value, sheet["B3"].value], ["New", "Cid"])
        self.assertIn("B4 has a comment", self.refused("xlsx", workbook(), self.delete(4, 4)))

    def test_tables_grow(self):
        rows = {"type": "add_rows", "sheet": "Other", "after_row": 13, "new_rows": [["a", 1]]}
        new = parts(self.change("xlsx", workbook(), rows).content)
        self.assertEqual(new["xl/tables/table1.xml"].count(b'ref="A11:B14"'), 2)
        header = self.refused("xlsx", workbook(), self.set("Other", A11="z"))
        self.assertIn("is a header of the table 'Stock'", header)
        for first, last, reason in [(11, 11, "has the headers"), (12, 13, "would have no rows")]:
            self.assertIn(
                reason, self.refused("xlsx", workbook(), self.delete(first, last, "Other"))
            )

    def test_adds_renames_and_deletes_sheets(self):
        columns = [{"header": "a", "format": "text"}, {"header": "b", "format": "percent"}]
        chart = {"title": "T", "kind": "pie", "categories": "a", "series": ["b"]}
        new = {"name": "New", "columns": columns, "rows": [["x & y", 0.5], ["z", "='My data'!C5"]]}
        add = {"type": "add_sheet", "new_sheet": {**new, "totals": ["b"], "chart": chart}}
        rename = {"type": "rename_sheet", "sheet": "My data", "new_name": "It's"}
        file = self.change("xlsx", workbook(), rename, add, self.add(3, [None, "Dan", 1]))
        book = self.open(file)
        self.assertEqual(book.sheetnames, ["It's", "Other", "New"])
        sheet = book["New"]
        self.assertEqual((sheet["A2"].value, sheet["B2"].number_format), ("x & y", "0.0%"))
        self.assertEqual((sheet["B3"].value, sheet["B4"].value), ("='It''s'!C6", "=SUM(B2:B3)"))
        self.assertTrue(sheet["A1"].font.bold)
        self.assertEqual(len(sheet._charts), 1)
        self.assertEqual(sheet.print_title_rows, "$1:$1")
        self.assertEqual(book["Other"]["B1"].value, "='It''s'!C6+SUM('It''s'!C2:C5)")
        self.assertIn(b"'It''s'!$C$2:$C$5", parts(file.content)["xl/charts/chart1.xml"])

        used = {"type": "delete_sheet", "deleted_sheet": "My data"}
        self.assertIn("uses the sheet 'My data'", self.refused("xlsx", workbook(), used))
        source = replaced(workbook(), "xl/worksheets/sheet1.xml", "Other!$A$1:$A$3", "$A$1:$A$3")
        file = self.change("xlsx", source, {"type": "delete_sheet", "deleted_sheet": "Other"})
        self.assertEqual(self.open(file).sheetnames, ["My data"])
        left = parts(file.content)
        self.assertFalse([name for name in left if "chart" in name or "table" in name])
        self.assertNotIn(b"secret", b"".join(left.values()))

    def test_formulas_that_share(self):
        """As Excel writes them: only the first cell has the text."""
        content = workbook()
        for row, new in [(2, 't="shared" ref="D2:D4" si="0">C2*2<'), (3, 't="shared" si="0"><')]:
            content = replaced(content, "xl/worksheets/sheet1.xml", f"<f>C{row}*2<", f"<f {new}")
        file = self.change("xlsx", content, self.set("My data", D2=1))
        sheet = self.open(file)["My data"]
        self.assertEqual([sheet["D2"].value, sheet["D3"].value], [1, "=C3*2"])
        sheet = self.open(self.change("xlsx", content, self.delete(2, 2)))["My data"]
        self.assertEqual(sheet["D2"].value, "=C2*2")

    def test_refuses(self):
        data = workbook()
        for change, reason in [
            (self.set("Nope", A1=1), "The sheets are: 'My data', 'Other'"),
            (self.set("My data", B8=1), "belongs to the joined cells A8:B8"),
            (self.set("My data", A1='=WEBSERVICE("http://a")'), "data from outside"),
            (self.set("My data", A1="=SORT(A1:A3)"), "more than one result"),
            (self.set("My data", A1="=B{row}"), "only works in new_rows"),
            (self.set("My data", ZZZ1=1), "no column ZZZ"),
            (self.add(50, [1]), "The sheet ends in row 10"),
            (self.add(1, ["=CALL(1)"]), "new row 1: the formula"),
            (self.delete(30, 40), "The sheet ends in row 10"),
        ]:
            with self.subTest(reason):
                self.assertIn(reason, self.refused("xlsx", data, change))
        nothing = self.refused("xlsx", data, self.set("My data", A2=1), self.set("Nope", A1=1))
        self.assertIn("No file was made, and no edit was done. Edit 2 (set_cells):", nothing)
        for edits, reason in [
            ([self.delete(2, 3), self.add(3, [1])], "Add the rows after one that stays"),
            ([self.delete(2, 3), self.set("my data", A3=1)], "A3 is in a row that is deleted"),
            ([self.add(3, [1]), self.add(3, [1])], "at the same place"),
        ]:
            models = EDITORS["xlsx"].model.model_validate({"edits": edits}).edits
            with self.assertRaisesRegex(NotPossible, reason):
                check_rows(models)

    def test_samples_of_our_own(self):
        """Without shared things, with more than one sheet and a chart."""
        add = {"type": "add_rows", "sheet": "Štvrťroky", "after_row": 5}
        add["new_rows"] = [["Q5", 1, 2, "=C{row}/B{row}-1"]]
        file = self.change("xlsx", sample("xlsx"), add)
        text = read.read(file.content)
        self.assertIn("6 | Q5 | 1 | 2 | =C6/B6-1\n7 |  | =SUM(B2:B6) | =SUM(C2:C6)", text)

    def test_moves_references(self):
        add, delete = Move("a", 4, 2), Move("a", 4, -2)
        for old, added, deleted in [
            ("A4+A5+A$7", "A4+A7+A$9", "A4+#REF!+A$5"),
            ("SUM(A1:A4)", "SUM(A1:A6)", "SUM(A1:A4)"),
            ("SUM(A4:A4)", "SUM(A4:A4)", "SUM(A4:A4)"),
            ("SUM(A5:A9,a!B5:B6)", "SUM(A7:A11,a!B7:B8)", "SUM(A5:A7,a!#REF!)"),
            ("SUM(A:A)+SUM(3:5)+b!A9", "SUM(A:A)+SUM(3:7)+b!A9", "SUM(A:A)+SUM(3:4)+b!A9"),
            ("INDEX(A1:A3,1):A9", "INDEX(A1:A3,1):A11", "INDEX(A1:A3,1):A7"),
            ('"A9"&T[A9]&LOG10(A9)', '"A9"&T[A9]&LOG10(A11)', '"A9"&T[A9]&LOG10(A7)'),
        ]:
            self.assertEqual(add.formula(old, "a"), added)
            self.assertEqual(delete.formula(old, "a"), deleted)
        # Sums that go on in every row.
        self.assertEqual(add.formula("SUM(A$1:A4)", "a", 4), "SUM(A$1:A4)")
        with self.assertRaises(NotPossible):
            add.formula("SUM(a:b!A1)", "a")
        self.assertEqual(renamed("a!A1+'a b'!A1+\"a!\"", "a", "x y"), "'x y'!A1+'a b'!A1+\"a!\"")
        self.assertEqual(renamed("'a b'!A1", "A B", "c"), "c!A1")


class DocumentTest(EditTest):
    def rich(self) -> bytes:
        """With a picture, a link of two runs and a word in several runs."""
        document = docx.Document()
        document.add_paragraph("Intro", style="Title")
        split = document.add_paragraph("The pri")
        split.add_run("ce is ").bold = True
        split.add_run("ten euros.")
        document.add_paragraph("").add_run().add_picture(picture(), width=Inches(1))
        document.add_paragraph("Same words")
        document.add_paragraph("Same words")
        table = document.add_table(2, 2)
        for cell, text in zip(table._cells, ["Who", "Room", "Eva", "12"], strict=True):
            cell.text = text
        document.add_paragraph("End")
        document.sections[0].header.paragraphs[0].text = "ACME price list"
        out = io.BytesIO()
        document.save(out)
        return out.getvalue()

    def text(self, file) -> str:
        return read.read(file.content)

    def replace(self, find: str, replace: str, everywhere: bool = False) -> dict:
        return {
            "type": "replace_text",
            "find": find,
            "replace": replace,
            "everywhere": everywhere,
        }

    def test_replaces_text_and_keeps_its_look(self):
        content = self.rich()
        file = self.change("docx", content, self.replace("price is ten", "cost is 9"))
        runs = docx.Document(io.BytesIO(file.content)).paragraphs[1].runs
        self.assertEqual([run.text for run in runs], ["The cost is 9", "", " euros."])
        old, new = parts(content), parts(file.content)
        self.assertEqual(old["word/media/image1.png"], new["word/media/image1.png"])
        self.assertEqual(old["word/header1.xml"], new["word/header1.xml"])
        file = self.change("docx", content, self.replace("price", "cost", True))
        self.assertIn("2 times", file.outline)
        self.assertIn(b"ACME cost list", parts(file.content)["word/header1.xml"])

    def test_rewrites_inserts_and_deletes(self):
        blocks = [
            {"type": "heading_2", "text": "More"},
            {"type": "numbered", "items": ["one", {"text": "two", "level": 1}]},
            {"type": "table", "header": ["a"], "rows": [["b"]]},
        ]
        file = self.change(
            "docx",
            self.rich(),
            {"type": "rewrite_paragraph", "paragraph": "The price", "new_text": "It **is** free."},
            {"type": "insert_blocks", "after": "It is", "blocks": blocks},
            {"type": "insert_blocks", "after": "Eva | 12", "blocks": blocks[:1]},
            {"type": "delete_blocks", "first": "End", "last": "End"},
            {"type": "insert_blocks", "after": None, "blocks": [blocks[0]]},
        )
        expected = (
            "# Intro\n\nIt is free.\n\n## More\n\n- one\n\n- two\n\na\nb\n\n"
            "Same words\n\nSame words\n\nWho | Room\nEva | 12\n\n## More\n\n## More\n"
        )
        self.assertEqual(self.text(file).strip(), expected.strip())
        runs = docx.Document(io.BytesIO(file.content)).paragraphs[1].runs
        self.assertEqual([run.bold for run in runs], [None, True, None])

    def test_deletes_pictures_for_good(self):
        delete = {"type": "delete_blocks", "first": "The price", "last": "End"}
        file = self.change("docx", self.rich(), delete)
        self.assertEqual(self.text(file).strip(), "# Intro")
        self.assertFalse([name for name in parts(file.content) if "media" in name])

    def test_changes_tables(self):
        file = self.change(
            "docx",
            sample("docx"),
            {"type": "set_table_row", "row": "Vývoj", "cells": ["Vývoj", "90", "**5 400 €**"]},
            {"type": "add_table_rows", "after_row": "Analýza", "rows": [["a", "b", "c"]] * 2},
            {"type": "delete_table_row", "deleted_row": "Skúšky a dlhší"},
        )
        rows = "Analýza | 16 | 960 €\na | b | c\na | b | c\nVývoj | 90 | 5 400 €\n\n"
        self.assertIn(rows, self.text(file))
        # Below the header, a new row does not look like it.
        add = {"type": "add_table_rows", "after_row": "Položka", "rows": [["a", "b", "c"]]}
        table = docx.Document(io.BytesIO(self.change("docx", sample("docx"), add).content)).tables[
            0
        ]
        self.assertIsNone(table.rows[1].cells[0].paragraphs[0].runs[0].bold)

    def test_adds_missing_styles(self):
        """Word only saves those that were used."""
        content = self.rich()
        for name in ("heading 2", "List Bullet", "List Number"):
            content = replaced(content, "word/styles.xml", f'w:val="{name}"', f'w:val="X{name}"')
        blocks = [
            {"type": "heading_2", "text": "More"},
            {"type": "bullets", "items": ["a"]},
            {"type": "numbered", "items": ["b"]},
        ]
        file = self.change(
            "docx", content, {"type": "insert_blocks", "after": None, "blocks": blocks}
        )
        document = docx.Document(io.BytesIO(file.content))
        self.assertTrue(self.text(file).strip().endswith("## More\n\n- a\n\n- b"))
        names = [paragraph.style.name for paragraph in document.paragraphs[-3:]]
        self.assertEqual(names, ["Heading 2", "List Bullet", "List Number"])

    def test_refuses(self):
        content = self.rich()
        link = '<w:hyperlink w:anchor="a"><w:r><w:t>link</w:t></w:r></w:hyperlink>'
        linked = replaced(content, "word/document.xml", "</w:p><w:sectPr", f"{link}</w:p><w:sectPr")
        for source, change, reason in [
            (content, self.replace("Same words", "a"), "is there 2 times"),
            (content, self.replace("nowhere", "a"), "is not there"),
            (content, self.replace("nowhere", "a", True), "is not there"),
            (
                content,
                {"type": "delete_blocks", "first": "Same", "last": "End"},
                "2 paragraphs are or begin with 'Same'",
            ),
            (
                content,
                {"type": "delete_blocks", "first": "End", "last": "Intro"},
                "before the first",
            ),
            (
                linked,
                {"type": "rewrite_paragraph", "paragraph": "End", "new_text": "a"},
                "more than text",
            ),
            (
                content,
                {"type": "set_table_row", "row": "Eva", "cells": ["a"]},
                "has 2 cells, but 1 were given",
            ),
        ]:
            with self.subTest(reason):
                self.assertIn(reason, self.refused("docx", source, change))


class DeckTest(EditTest):
    def deck(self, file):
        return pptx.Presentation(io.BytesIO(file.content))

    def titles(self, file) -> list[str]:
        return [slide.shapes.title.text for slide in self.deck(file).slides]

    def test_changes_texts(self):
        everywhere = {"type": "replace_text", "only_slide": None}
        items = ["Nový **bod**", {"text": "pod ním", "level": 1}]
        file = self.change(
            "pptx",
            sample("pptx"),
            {**everywhere, "find": "zákazníci", "replace": "klienti"},
            {**everywhere, "only_slide": 1, "find": "2026", "replace": "2027"},
            {"type": "set_items", "slide": 2, "old_text": "Tržby vzrástli", "items": items},
            {"type": "set_notes", "slide": 1, "notes": "Vitajte"},
            {"type": "set_notes", "slide": 2, "notes": ""},
        )
        text = read.read(file.content)
        self.assertIn("Výsledky 2027\n\nPrehľad pre vedenie\n\nNotes: Vitajte", text)
        self.assertIn("Čo sa podarilo\n\nNový bod\n  pod ním\n\n## Slide 3", text)
        self.assertIn("Traja noví klienti", text)
        self.assertIn("Najlepší klienti", text)

    def test_changes_tables_and_charts(self):
        series = [{"name": "2027", "values": [1, None]}]
        file = self.change(
            "pptx",
            sample("pptx"),
            {
                "type": "set_table_row",
                "slide": 4,
                "row": "Žltý kôň",
                "cells": ["Žltý kôň", "1", "2 €"],
            },
            {
                "type": "add_table_rows",
                "slide": 4,
                "after_row": "Zákazník",
                "rows": [["a", "b", "c"], ["d", "e", "f"]],
            },
            {"type": "delete_table_row", "slide": 4, "deleted_row": "Ľubovňa"},
            {"type": "set_chart", "slide": 5, "categories": ["x", "y"], "series": series},
        )
        text = read.read(file.content)
        self.assertIn("Tržby\na | b | c\nd | e | f\nŽltý kôň | 1 | 2 €\nČuč", text)
        self.assertIn(" | x | y\n2027 | 1 | \n", text)
        [table] = [shape.table for shape in self.deck(file).slides[3].shapes if shape.has_table]
        self.assertIsNone(table.cell(1, 0).text_frame.paragraphs[0].runs[0].font.bold)

    def test_adds_moves_and_deletes_slides(self):
        def add(after: int, title: str) -> dict:
            new = {"type": "bullets", "title": title, "items": ["a"]}
            return {"type": "add_slide", "after_slide": after, "new_slide": new}

        old = self.titles(edit.File("", "", sample("pptx"), ""))
        file = self.change(
            "pptx",
            sample("pptx"),
            {"type": "delete_slide", "deleted_slide": 2},
            add(2, "A"),
            add(2, "B"),
            {"type": "move_slide", "moved_slide": 6, "after_slide": 0},
            add(0, "C"),
        )
        self.assertEqual(self.titles(file), [old[5], "C", old[0], "A", "B", *old[2:5]])
        content = parts(file.content)
        self.assertNotIn("Spomenúť".encode(), b"".join(content.values()))
        self.assertEqual(len({name for name in content if "slides/slide" in name}), 8)

    def test_keeps_pictures_and_places(self):
        deck = pptx.Presentation(io.BytesIO(sample("pptx")))
        deck.slides[0].shapes.add_picture(picture(), SlideInches(1), SlideInches(1))
        out = io.BytesIO()
        deck.save(out)
        replace = {"type": "replace_text", "only_slide": 2, "find": "17 %", "replace": "18 %"}
        file = self.change("pptx", out.getvalue(), replace)
        old, new = parts(out.getvalue()), parts(file.content)
        touched = {name for name in old if old[name] != new.get(name)}
        self.assertEqual(touched, {"ppt/slides/slide2.xml"})

    def test_refuses(self):
        content = sample("pptx")
        text = {"type": "replace_text", "only_slide": 3, "find": "noví", "replace": "a"}
        twice = {**text, "only_slide": 2, "find": "na"}
        for change, reason in [
            ({"type": "delete_slide", "deleted_slide": 9}, "no slide 9. The deck has 6 slides"),
            ({**text, "find": "nowhere"}, "is not there"),
            (twice, "times. Use more"),
            (
                {
                    "type": "set_chart",
                    "slide": 1,
                    "categories": ["a"],
                    "series": [{"name": "a", "values": [1]}],
                },
                "0 charts, not one",
            ),
            ({"type": "move_slide", "moved_slide": 1, "after_slide": 1}, "after itself"),
        ]:
            with self.subTest(reason):
                self.assertIn(reason, self.refused("pptx", content, change))


if __name__ == "__main__":
    unittest.main()
