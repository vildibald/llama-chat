import base64
import io
import json
import unittest
from unittest import mock

import docx
import xlsxwriter

from chat_docs import details
from chat_docs.tools import Refused

from .samples import timesheet
from .test_edit import picture, sample, workbook

READERS = {reader.suffix: reader for reader in details.READERS}


class DetailsTest(unittest.TestCase):
    def read(self, suffix: str, content: bytes, **arguments) -> str:
        file = {"name": "a", "content": base64.b64encode(content).decode()}
        return details.run(READERS[suffix], {"file": file, **arguments})

    def refused(self, suffix: str, content: bytes, **arguments) -> str:
        with self.assertRaises(Refused) as caught:
            self.read(suffix, content, **arguments)
        return str(caught.exception)

    def test_schemas_and_examples(self):
        for reader in READERS.values():
            self.assertEqual(reader.schema()["required"], ["file"])
            self.assertNotIn("discriminator", json.dumps(reader.schema()))
            reader.model.model_validate_json(reader.example())

    def test_lists_sheets(self):
        text = self.read("xlsx", workbook())
        self.assertEqual(
            text,
            '- "My data": A1:D10\n- "Other": A1:B13\nNames: Prices = \'My data\'!$C$2:$C$4',
        )

    def test_shows_a_sheet(self):
        text = self.read("xlsx", workbook(), sheet="my data")
        for line in [
            'Sheet "My data"',
            "Number formats: A2:A4 d.m.yyyy; C2:C5, D2:D4 0.00 €",
            "Bold: A1:D1, B5",
            "Joined cells: A8:B8",
            "Conditional formats: C2:C4 dataBar",
            "Rules for input: B2:B4 list Other!$A$1:$A$3",
            "Comments: B4: Ask him",
            "Objects: 1 picture",
            "2 | 2025-12-10 | Ann | 10 | 20 (=C2*2)",
        ]:
            self.assertIn(line, text.split("\n"))
        text = self.read("xlsx", workbook(), sheet="Other")
        self.assertIn("Tables: Stock A11:B13\nObjects: 1 chart\n", text)

    def test_shows_the_look(self):
        out = io.BytesIO()
        with xlsxwriter.Workbook(out) as book:
            sheet = book.add_worksheet("A")
            look = {"bg_color": "#FF0000", "font_color": "#00FF00"}
            sheet.write_row(0, 0, [1, 2], book.add_format(look))
            sheet.set_column(0, 1, 20)
            sheet.set_column(3, 3, 5, None, {"hidden": True})
            sheet.set_row(2, None, None, {"hidden": True})
            sheet.freeze_panes(1, 0)
            sheet.autofilter("A1:B3")
            sheet.protect()
        text = self.read("xlsx", out.getvalue(), sheet="A")
        for line in [
            "Fills: A1:B1 #FF0000",
            "Font colors: A1:B1 #00FF00",
            "Widths: A:B 20.7",
            "Hidden columns: D:D",
            "Hidden rows: 3",
            "Frozen: 1 row, 0 columns",
            "Filter: A1:B3",
            "Protection: the sheet is protected",
        ]:
            self.assertIn(line, text.split("\n"))

    def test_shows_a_part_of_a_sheet(self):
        text = self.read("xlsx", timesheet(), sheet="May", cells="B3:D6")
        self.assertIn("Number formats: B3:B4 hh:mm; C3:C6 [hh]:mm\n", text)
        self.assertIn("which new cells get: D:D [hh]:mm\n", text)
        self.assertIn("\nrow | B | C\n3 | 8:00 | 30:00\n", text)
        self.assertNotIn("7:20", text)
        self.assertIn("[No values]", self.read("xlsx", timesheet(), sheet="May", cells="F9:G9"))
        wrong = self.refused("xlsx", timesheet(), sheet="May", cells="D6:B3")
        self.assertIn("upper left", wrong)
        self.assertIn("The sheets are: 'May'", self.refused("xlsx", timesheet(), sheet="June"))

    def test_says_how_to_read_on(self):
        out = io.BytesIO()
        with xlsxwriter.Workbook(out) as book:
            sheet = book.add_worksheet("A")
            for row in range(5000):
                sheet.write_row(row, 0, ["some text", row])
        text = self.read("xlsx", out.getvalue(), sheet="A")
        self.assertLess(len(text), details.MAX_SHOWN + 100)
        last, rest = text.split("\n")[-2:]
        cells = rest.removeprefix("[Cut here. Read on with cells ").removesuffix(".]")
        self.assertEqual(cells, f"A{int(last.split(' | ')[0]) + 1}:B5000")
        self.assertIn(
            f"\n{cells[1:5]} | some", self.read("xlsx", out.getvalue(), sheet="A", cells=cells)
        )

    def test_shows_a_document(self):
        source = docx.Document()
        source.sections[0].header.paragraphs[0].text = "Our company"
        source.add_heading("Plan", 1)
        source.add_paragraph("Look").add_run().add_picture(picture())
        source.add_table(1, 2).cell(0, 1).text = "x"
        source.add_comment(source.paragraphs[0].runs, text="Why?", author="Eva")
        out = io.BytesIO()
        source.save(out)
        text = self.read("docx", out.getvalue())
        self.assertTrue(text.startswith("Section 1: page 21.6 x 27.9 cm, margins "), text)
        for part in [
            "\nHeader: Our company\n",
            "\n[Heading 1] Plan\n[Normal] Look [1 picture]\n",
            "\n[Table with 1 row, Normal Table]\n | x\n[End of the table]\n",
            "\nComments:\n- Eva: Why?",
        ]:
            self.assertIn(part, text)
        self.assertEqual(self.read("docx", out.getvalue(), start=20), text[20:])
        self.assertIn("It ends after", self.refused("docx", out.getvalue(), start=9999))
        with mock.patch.object(details, "MAX_SHOWN", 30):
            cut = details.show("docx", {}, out.getvalue())
        self.assertEqual(cut, f"{text[:30]}\n[{len(text)} characters. Read on with start 30.]")

    def test_shows_slides(self):
        text = self.read("pptx", sample("pptx"))
        self.assertTrue(text.startswith("6 slides, 33.9 x 19.1 cm\n\n## Slide 1, layout "))
        self.assertIn('- placeholder title "Title 1" at 1.9, 1.1, 30.1 x 2.5 cm\n', text)
        self.assertIn("\nNotes: Zľavy sú už odpočítané.\n", text)
        one = self.read("pptx", sample("pptx"), slide=5)
        self.assertIn('- chart "Chart 2"', one)
        self.assertEqual(one.count("## Slide"), 1)
        self.assertIn("There is no slide 7", self.refused("pptx", sample("pptx"), slide=7))
        with mock.patch.object(details, "MAX_SHOWN", 400):
            cut = details.show("pptx", {}, sample("pptx"))
        self.assertTrue(cut.endswith("[Slides from 2 on are missing. Read them one by one.]"), cut)

    def test_refuses(self):
        self.assertIn("use the tool read_docx", self.refused("xlsx", sample("docx")))
        self.assertIn("Only .xlsx", self.refused("xlsx", b"%PDF-1.4"))
        self.assertIn("damaged", self.refused("xlsx", b"PK\x03\x04"))
        wrong = self.refused("xlsx", timesheet(), cells="A")
        self.assertIn("- cells: ", wrong)
        self.assertNotIn("No file was made", wrong)
        with self.assertRaises(Refused):
            details.run(READERS["xlsx"], {"file": 1})
