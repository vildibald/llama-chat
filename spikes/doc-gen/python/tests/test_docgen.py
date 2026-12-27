import json
import re
import unittest
import zipfile
from io import BytesIO
from pathlib import Path

import docx
import pptx
from pydantic import ValidationError

from docgen import deck, document, model, workbook

ROOT = Path(__file__).parents[2]


def source(name: str) -> dict:
    return json.loads((ROOT / "input" / f"{name}.json").read_text())


class WorkbookTest(unittest.TestCase):
    def test_renders(self):
        file = workbook.render(model.Workbook.model_validate(source("workbook")))
        with zipfile.ZipFile(BytesIO(file)) as archive:
            sheet = archive.read("xl/worksheets/sheet1.xml").decode()
            strings = archive.read("xl/sharedStrings.xml").decode()
            self.assertIn("xl/charts/chart1.xml", archive.namelist())
        # No result, so that every program calculates it.
        self.assertEqual(set(re.findall("</f><v>(.*?)</v>", sheet)), {""})
        # A text that looks like a formula stays a text.
        self.assertIn("=nie je vzorec", strings)
        self.assertNotIn("nie je vzorec", sheet)

    def test_rejects_wrong_input(self):
        for change in [
            {"color": "red"},
            {"rows": [["2026-01-15"]]},
            {"totals": ["Marža"]},
            {"name": "a/b"},
        ]:
            wrong = source("workbook")
            wrong["sheets"][0] |= change
            with self.subTest(change), self.assertRaises(ValidationError):
                model.Workbook.model_validate(wrong)


class DocumentTest(unittest.TestCase):
    def test_renders(self):
        file = document.render(model.Document.model_validate(source("document")))
        result = docx.Document(BytesIO(file))
        self.assertEqual(result.core_properties.title, "Správa o projekte")
        styles = [paragraph.style.name for paragraph in result.paragraphs]
        self.assertEqual(styles.count("Heading 1"), 2)
        self.assertEqual(len(result.tables[0].rows), 4)
        numbers = {
            paragraph._p.pPr.numPr.numId.val
            for paragraph in result.paragraphs
            if paragraph.style.name == "List Number"
        }
        self.assertEqual(len(numbers), 2, "each list counts from one")

    def test_rejects_wrong_input(self):
        for block in [
            {"type": "picture"},
            {"type": "heading", "level": 9, "text": "a"},
            {"type": "table", "header": ["a"], "rows": [["b", "c"]]},
        ]:
            with self.subTest(block), self.assertRaises(ValidationError):
                model.Document.model_validate({"title": "a", "blocks": [block]})


class DeckTest(unittest.TestCase):
    def check(self, file):
        result = pptx.Presentation(file)
        self.assertEqual(round(result.slide_width / result.slide_height, 2), 1.78)
        title, bullets, *charts = result.slides
        self.assertEqual(title.placeholders[1].text, "Prehľad pre vedenie")
        levels = [p.level for p in bullets.placeholders[1].text_frame.paragraphs]
        self.assertEqual(levels, [0, 1, 0, 0])
        self.assertIn("2027", bullets.notes_slide.notes_text_frame.text)
        for slide in charts:
            self.assertTrue(slide.shapes.title.text)
            chart = next(shape.chart for shape in slide.shapes if shape.has_chart)
            self.assertIsNotNone(chart.part.chart_workbook.xlsx_part, "the data can be edited")
            self.assertGreater(len(chart.plots[0].categories), 2)

    def test_renders(self):
        self.check(BytesIO(deck.render(model.Deck.model_validate(source("deck")))))

    def test_deckwright_is_as_complete(self):
        self.check(ROOT / "output/rust/deck-deckwright.pptx")

    def test_rejects_wrong_input(self):
        chart = source("deck")["slides"][2]
        for slide in [
            {"type": "title"},
            chart | {"kind": "radar"},
            chart | {"categories": ["Q1"]},
        ]:
            with self.subTest(slide), self.assertRaises(ValidationError):
                model.Deck.model_validate({"title": "a", "slides": [slide]})


if __name__ == "__main__":
    unittest.main()
