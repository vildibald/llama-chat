import json
import re
import tempfile
import unittest
import zipfile
from io import BytesIO
from pathlib import Path

import docx
import pptx
from pptx.util import Inches

from chat_docs import deck, document, text
from chat_docs.tools import Refused, file_name, make_tools, run

SAMPLES = Path(__file__).parents[1] / "samples"
TOOLS = {tool.suffix: tool for tool in make_tools()}


def make(suffix: str, arguments: dict):
    return run(TOOLS[suffix], arguments)


def sample(suffix: str) -> dict:
    return json.loads((SAMPLES / f"{suffix}.json").read_text())


def parts(content: bytes) -> dict[str, bytes]:
    """The content of an archive, and of archives in it, without times."""
    out = {}
    with zipfile.ZipFile(BytesIO(content)) as archive:
        for name in archive.namelist():
            part = archive.read(name)
            if name.endswith(".xlsx"):
                out |= {f"{name}/{inner}": value for inner, value in parts(part).items()}
            else:
                out[name] = re.sub(rb"(<dcterms:\w+ [^>]*>)[^<]*", rb"\1", part)
    return out


def sheet(columns: list, rows: list, **more) -> dict:
    columns = [{"header": header, "format": kind} for header, kind in columns]
    return {"title": "a", "sheets": [{"name": "a", "columns": columns, "rows": rows, **more}]}


def words(block: dict) -> dict:
    return {"title": "a", "blocks": [block]}


def slides(*slides: dict) -> dict:
    return {"title": "a", "slides": list(slides)}


class ToolsTest(unittest.TestCase):
    def refused(self, suffix: str, arguments: dict) -> str:
        with self.assertRaises(Refused) as caught:
            make(suffix, arguments)
        return str(caught.exception)

    def test_samples_are_as_expected(self):
        """After a wanted change: `make samples`, look at the files, and commit them."""
        for suffix in TOOLS:
            with self.subTest(suffix):
                expected = parts((SAMPLES / f"sample.{suffix}").read_bytes())
                self.assertEqual(parts(make(suffix, sample(suffix)).content), expected)

    def test_schemas_are_plain(self):
        for tool in TOOLS.values():
            schema = json.dumps(tool.schema())
            self.assertNotIn("discriminator", schema)
            self.assertIn('"additionalProperties": false', schema)

    def test_kinds_differ_in_required_fields(self):
        """See `Block` in the model."""
        for suffix in ("docx", "pptx"):
            kinds = TOOLS[suffix].schema()["$defs"].values()
            needed = [set(kind["required"]) for kind in kinds if "type" in kind["properties"]]
            self.assertGreater(len(needed), 3)
            self.assertFalse([(a, b) for a in needed for b in needed if a < b])

    def test_examples_are_right(self):
        for tool in TOOLS.values():
            run(tool, json.loads(tool.example()))

    def test_outline(self):
        file = make("pptx", sample("pptx"))
        self.assertEqual(file.name, "Výsledky 2026.pptx")
        self.assertIn("4. Najlepší zákazníci (table with 3 rows)", file.outline)
        self.assertIn("Sums in row 6: Kusy, Spolu", make("xlsx", sample("xlsx")).outline)
        self.assertIn("## Postup\n  list of 6 items", make("docx", sample("docx")).outline)

    def test_file_names(self):
        for title, name in {
            "Správa: 1/2026 *návrh*": "Správa 1 2026 návrh",
            "../../etc/passwd": "etc passwd",
            "…": "file",
            "C\u030cu": "Ču",
            "a" * 200: "a" * 80,
        }.items():
            self.assertEqual(file_name(title), name)

    def test_accepts_a_list_in_a_text(self):
        block = [{"type": "paragraph", "text": "a"}]
        make("docx", {"title": "[1]", "blocks": json.dumps(block)})

    def test_errors_are_short_and_say_where(self):
        message = self.refused("docx", {"title": "a", "blocks": [{"type": "table"}, {"text": "a"}]})
        self.assertIn("- blocks[0].header: Field required", message)
        self.assertIn("- blocks[1]: The field 'type' is missing", message)
        rows = [[5]] * 100
        message = self.refused("docx", words({"type": "table", "header": ["a"], "rows": rows}))
        self.assertLess(len(message), 2000)
        self.assertIn("more", message)

    def test_control_characters_are_left_out(self):
        file = make("docx", words({"type": "paragraph", "text": "a\x00\x1fb"}))
        self.assertEqual(docx.Document(BytesIO(file.content)).paragraphs[-1].text, "ab")

    # Workbooks

    def test_cells(self):
        columns = [("a", "text"), ("b", "number"), ("c", "date"), ("d", "text"), ("e", "integer")]
        rows = [["=1+1", "=1+1", "2026-01-02", 5, "7"], [None, None, None, None, None]]
        content = make("xlsx", sheet(columns, rows)).content
        xml = parts(content)["xl/worksheets/sheet1.xml"].decode()
        self.assertIn("<f>1+1</f><v></v>", xml, "no result, so that every program calculates it")
        self.assertEqual(xml.count("<f>"), 1, "a formula in a text column is text")
        self.assertRegex(xml, r'<c r="C2" s="\d+"><v>46024</v>')
        self.assertRegex(xml, r'<c r="D2" s="\d+"><v>5</v>')
        self.assertRegex(xml, r'<c r="E2" s="\d+"><v>7</v>')

    def test_formulas_do_not_belong_into_text_columns(self):
        columns = [("a", "text"), ("b", "number")]
        for cell in [
            '=IF(D2>C2,"Yes","No")',
            "=B2&C2",
            "= -$B$2",
            "='My sheet'!A1",
            "=Prices!B2",
            "=TODAY()",
        ]:
            with self.subTest(cell):
                message = self.refused("xlsx", sheet(columns, [[cell, 1]]))
                self.assertIn("row 1, column 'a'", message)
                self.assertIn("the format number", message)
                make("xlsx", sheet(columns, [["x", cell]]))
        # Texts, and formulas that the user wants to read.
        texts = ["=nie je vzorec", "=", "==>", "'=SUM(A1:A3)", "'quoted'"]
        content = make("xlsx", sheet(columns, [[text, 1] for text in texts])).content
        files = parts(content)
        self.assertNotIn(b"<f>", files["xl/worksheets/sheet1.xml"])
        shown = files["xl/sharedStrings.xml"].decode()
        self.assertIn(">=SUM(A1:A3)<", shown)
        self.assertIn(">'quoted'<", shown)

    def test_new_functions_get_their_prefix(self):
        content = make("xlsx", sheet([("a", "number")], [["=XLOOKUP(1,B1:B2,C1:C2)"]])).content
        self.assertIn(b"_xlfn.XLOOKUP", parts(content)["xl/worksheets/sheet1.xml"])

    def test_wrong_cells(self):
        for kind, cell, reason in [
            ("number", "abc", "not a number"),
            ("number", "inf", "not a number"),
            ("integer", 0.5, "not a whole number"),
            ("number", "nan", "not a number"),
            ("date", "1.2.2026", "YYYY-MM-DD"),
            ("date", 5, "YYYY-MM-DD"),
            ("date", "1800-01-01", "YYYY-MM-DD"),
            ("number", "=SUM(A1", "incomplete"),
            ("number", "=", "incomplete"),
            ("number", "=SUM(A1;A2)", "commas"),
            ("number", '=WEBSERVICE("http://a")', "not allowed"),
            ("number", "=_xlfn.webservice (A1)", "not allowed"),
            ("number", '=INDIRECT("A1")', "not allowed"),
            ("number", '=HYPERLINK("http://a")', "not allowed"),
            ("number", "=[other.xlsx]a!A1", "not allowed"),
            ("number", "='file:///a.ods'#$a.A1", "not allowed"),
            ("number", "=cmd|'/C calc'!A0", "not allowed"),
        ]:
            with self.subTest(cell):
                message = self.refused("xlsx", sheet([("Suma", kind)], [[cell]]))
                self.assertIn("row 1, column 'Suma'", message)
                self.assertIn(reason, message)

    def test_wrong_workbooks(self):
        columns = [("a", "text"), ("b", "number")]
        row = [["x", 1]]
        chart = {"title": "t", "kind": "line", "categories": "a", "series": ["b"]}
        for arguments, reason in [
            (sheet(columns, [["x"]]), "row 1 has 1 cells"),
            (sheet(columns, row, name="a/b"), "sheets[0].name"),
            (sheet(columns, row, totals=["c"]), "no such columns"),
            (sheet(columns, row, chart=chart | {"series": ["c"]}), "no such columns"),
            (sheet(columns, [], chart=chart), "needs rows"),
            (sheet([("a", "text"), ("A", "text")], row), "header of its own"),
            (sheet(columns, row, color="red"), "color"),
            (sheet(columns, row * 30_000), "50000 cells"),
            ({"title": "a", "sheets": sheet(columns, row)["sheets"] * 2}, "name of its own"),
        ]:
            with self.subTest(reason):
                self.assertIn(reason, self.refused("xlsx", arguments))

    # Documents

    def test_lists_count_from_one(self):
        items = ["a", {"text": "b", "level": 1}, "c", {"text": "d", "level": 1}]
        block = {"type": "numbered", "items": items}
        file = make("docx", {"title": "a", "blocks": [block, block]})
        result = docx.Document(BytesIO(file.content)).paragraphs[1:]
        numbers = [paragraph._p.pPr.numPr.numId.val for paragraph in result]
        self.assertEqual(numbers[0], numbers[2])
        self.assertEqual(len(set(numbers)), 6)

    def test_new_page(self):
        heading = {"type": "heading_1", "text": "b"}
        blocks = [heading, heading | {"new_page": True}]
        file = make("docx", {"title": "a", "blocks": blocks})
        result = docx.Document(BytesIO(file.content)).paragraphs
        breaks = [paragraph.paragraph_format.page_break_before for paragraph in result]
        self.assertEqual(breaks, [None, None, True])

    def test_wrong_documents(self):
        for block, reason in [
            ({"type": "picture"}, "blocks[0]"),
            ({"type": "heading_9", "text": "a"}, "'heading_1', 'heading_2'"),
            ({"type": "bullets", "items": []}, "blocks[0].items"),
            ({"type": "table", "header": ["a"], "rows": [["b", "c"]]}, "row 1 has 2 cells"),
            ({"type": "table", "header": ["a"], "rows": [["b"]] * 10_001}, "10000 cells"),
        ]:
            with self.subTest(reason):
                self.assertIn(reason, self.refused("docx", words(block)))

    # Decks

    def test_too_much_text(self):
        long = "slovo " * 20
        for slide in [
            {"type": "bullets", "items": [long] * 8},
            {"type": "columns", "left": ["a"], "right": [long] * 4},
            {"type": "table", "header": ["a"] * 6, "rows": [[long] * 6] * 3},
        ]:
            with self.subTest(slide["type"]):
                self.assertIn("split it", self.refused("pptx", slides(slide | {"title": "a"})))
        make("pptx", slides({"type": "bullets", "title": "a", "items": ["short"] * 12}))

    def test_wrong_decks(self):
        chart = {"type": "chart", "title": "a", "kind": "pie", "categories": ["a"]}
        one = {"name": "b", "values": [1]}
        for slide, reason in [
            (chart | {"kind": "radar", "series": [one]}, "slides[0].kind"),
            (chart | {"series": [one, one]}, "only one series"),
            (chart | {"series": [{"name": "b", "values": [1, 2]}]}, "as many values"),
            ({"type": "title"}, "slides[0].title"),
        ]:
            with self.subTest(reason):
                self.assertIn(reason, self.refused("pptx", slides(slide)))

    def test_charts_can_be_edited_and_notes_are_kept(self):
        result = pptx.Presentation(BytesIO(make("pptx", sample("pptx")).content))
        [chart] = [shape.chart for shape in result.slides[4].shapes if shape.has_chart]
        self.assertIsNotNone(chart.part.chart_workbook.xlsx_part)
        self.assertIn("odpočítané", result.slides[3].notes_slide.notes_text_frame.text)


class TextTest(unittest.TestCase):
    def test_marks(self):
        for source, expected in {
            "a **b** *c* ***d***": [
                ("a ", False, False),
                ("b", True, False),
                (" ", False, False),
                ("c", False, True),
                (" ", False, False),
                ("d", True, True),
            ],
            "**a *b***": [("a ", True, False), ("b", True, True)],
            "2*3*4 a * b * c **": [("2*3*4 a * b * c **", False, False)],
        }.items():
            with self.subTest(source):
                self.assertEqual(text.runs(source), expected)


class TemplateTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)

    def tools(self):
        return {tool.suffix: tool for tool in make_tools(self.folder)}

    def test_document(self):
        own = docx.Document()
        own.styles["Heading 1"].font.name = "Georgia"
        own.sections[0].header.paragraphs[0].text = "Firma, s. r. o."
        own.add_heading("Sample heading")
        own.add_table(2, 2)
        own.save(self.folder / "document.docx")
        result = docx.Document(BytesIO(run(self.tools()["docx"], sample("docx")).content))
        self.assertEqual(result.styles["Heading 1"].font.name, "Georgia")
        self.assertEqual(result.sections[0].header.paragraphs[0].text, "Firma, s. r. o.")
        self.assertEqual(result.paragraphs[0].text, "Správa o projekte")
        self.assertEqual(len(result.tables), 1)

    def test_deck_in_another_language(self):
        own = pptx.Presentation()
        own.slide_width = Inches(16)
        for number, layout in enumerate(own.slide_layouts):
            layout.name = f"Rozloženie {number}"
        own.slide_layouts[1].placeholders[1].left = Inches(3)
        for layout in list(own.slide_layouts)[:3]:
            own.slides.add_slide(layout).shapes.title.text = "Sample slide"
        own.save(self.folder / "deck.pptx")
        content = run(self.tools()["pptx"], sample("pptx")).content
        result = pptx.Presentation(BytesIO(content))
        self.assertEqual(result.slide_width, Inches(16))
        self.assertEqual(len(result.slides), len(sample("pptx")["slides"]))
        self.assertNotIn(b"Sample slide", b"".join(parts(content).values()))
        self.assertEqual(result.slides[1].slide_layout.name, "Rozloženie 1")
        self.assertEqual(result.slides[4].shapes[-1].left, Inches(3), "a chart takes the place")

    def test_only_one_template(self):
        deck.neutral().save(self.folder / "deck.pptx")
        self.assertEqual(run(self.tools()["docx"], sample("docx")).name, "Správa o projekte.docx")

    def test_unusable(self):
        own = document.neutral()
        own.styles["List Number 2"].delete()
        own.save(self.folder / "document.docx")
        with self.assertRaisesRegex(ValueError, "'List Number 2' is missing"):
            self.tools()
        (self.folder / "document.docx").unlink()

        own = pptx.Presentation()
        own.slide_layouts.remove(own.slide_layouts[3])
        own.save(self.folder / "deck.pptx")
        with self.assertRaisesRegex(ValueError, "a title and two contents"):
            self.tools()
        (self.folder / "deck.pptx").write_text("no archive")
        with self.assertRaisesRegex(ValueError, "cannot be opened"):
            self.tools()


if __name__ == "__main__":
    unittest.main()
