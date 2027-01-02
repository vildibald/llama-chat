import datetime
import unittest
import zipfile
from io import BytesIO
from pathlib import Path
from unittest import mock

import xlsxwriter
from pypdf import PdfReader, PdfWriter

from chat_docs import read
from chat_docs.read import Unreadable

from .samples import timesheet

SAMPLES = Path(__file__).parents[1] / "samples"


def pdf(*pages: str) -> bytes:
    """One line of text on each page."""
    objects = ["<</Type/Catalog/Pages 2 0 R>>", "", "<</Type/Font/Subtype/Type1/BaseFont/Arial>>"]
    kids = []
    for text in pages:
        stream = f"BT /F 12 Tf 50 700 Td ({text}) Tj ET" if text else ""
        objects.append(f"<</Length {len(stream)}>>stream\n{stream}\nendstream")
        objects.append(
            f"<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 800]/Contents {len(objects)} 0 R"
            "/Resources<</Font<</F 3 0 R>>>>>>"
        )
        kids.append(f"{len(objects)} 0 R")
    objects[1] = f"<</Type/Pages/Count {len(kids)}/Kids[{' '.join(kids)}]>>"
    out, places = "%PDF-1.4\n", []
    for number, content in enumerate(objects, 1):
        places.append(len(out))
        out += f"{number} 0 obj{content}endobj\n"
    table = "".join(f"{place:010} 00000 n \n" for place in places)
    size = len(objects) + 1
    end = f"trailer<</Size {size}/Root 1 0 R>>\nstartxref\n{len(out)}\n%%EOF"
    return f"{out}xref\n0 {size}\n0000000000 65535 f \n{table}{end}".encode()


def locked(password: str) -> bytes:
    writer = PdfWriter(clone_from=PdfReader(BytesIO(pdf("Secret plan"))))
    writer.encrypt(password, "owner", algorithm="AES-256")
    out = BytesIO()
    writer.write(out)
    return out.getvalue()


def archive(**parts: bytes) -> bytes:
    out = BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as file:
        for name, content in parts.items():
            file.writestr(name.replace("__", "/").replace("_xml", ".xml"), content)
    return out.getvalue()


def replaced(suffix: str, part: str, old: str, new: str) -> bytes:
    """A sample with a change in one of its parts."""
    out = BytesIO()
    with (
        zipfile.ZipFile(SAMPLES / f"sample.{suffix}") as source,
        zipfile.ZipFile(out, "w") as file,
    ):
        for name in source.namelist():
            content = source.read(name)
            if name == part:
                assert old.encode() in content
                content = content.replace(old.encode(), new.encode(), 1)
            file.writestr(name, content)
    return out.getvalue()


class ReadTest(unittest.TestCase):
    def refused(self, content: bytes, reason: str) -> None:
        with self.assertRaises(Unreadable) as caught:
            read.read(content)
        self.assertIn(reason, str(caught.exception))

    def test_documents(self):
        text = read.read((SAMPLES / "sample.docx").read_bytes())
        self.assertTrue(text.startswith("# Správa o projekte\n"))
        self.assertIn("\n## Hotové\n", text)
        self.assertIn("\n- Klient protokolu MCP\n", text)
        self.assertRegex(text, r"\n.+ \| .*4 800 €")

    def test_documents_with_changes_and_forms(self):
        run = "<w:r><w:t>{}</w:t></w:r>"
        added = (
            "<w:p><w:ins>" + run.format("Added") + "</w:ins>"
            "<w:del><w:r><w:delText>Removed</w:delText></w:r></w:del></w:p>"
            "<w:sdt><w:sdtContent><w:p>" + run.format("Field") + "</w:p></w:sdtContent></w:sdt>"
            "<w:tbl><w:tr><w:tc><w:tbl><w:tr><w:tc><w:p>"
            + run.format("Inner")
            + "</w:p></w:tc></w:tr></w:tbl></w:tc></w:tr></w:tbl>"
        )
        text = read.read(replaced("docx", "word/document.xml", "<w:body>", "<w:body>" + added))
        self.assertTrue(text.startswith("Added\n\nField\n\nInner\n"), text[:80])
        self.assertNotIn("Removed", text)

    def test_workbooks(self):
        text = read.read((SAMPLES / "sample.xlsx").read_bytes())
        self.assertIn('## Sheet "Predaj"\n\nFormats: A2:A6 yyyy-mm-dd; C2:C6 #,##0; D2:D6, ', text)
        self.assertIn("; E2:E6 0.0%\n\nrow | A | B | C | D | E | F\n1 | Dátum |", text)
        # Our files have no results.
        self.assertIn("| 45 | 129 | 0 | =C3*D3*(1-E3)", text)
        self.assertIn("5 | 2026-04-30 | =nie je vzorec |", text)

    def test_results_of_formulas(self):
        out = BytesIO()
        with xlsxwriter.Workbook(out) as book:
            sheet = book.add_worksheet("A")
            sheet.write_row(0, 1, [0.1 + 0.2, True, "a\nb"])
            sheet.write_formula(4, 0, "=B1*2", None, 0.6)
            sheet.write_datetime(
                4,
                1,
                datetime.datetime(2026, 1, 2, 3, 4),
                book.add_format({"num_format": "yyyy-mm-dd hh:mm"}),
            )
            book.add_worksheet("B").hide()
        self.assertEqual(
            read.read(out.getvalue()),
            '## Sheet "A"\n\nFormats: B5 yyyy-mm-dd hh:mm\n\n'
            "row | A | B | C | D\n1 |  | 0.3 | True | a b\n"
            '5 | 0.6 (=B1*2) | 2026-01-02 3:04\n\n## Sheet "B" (hidden)\n\n[Empty]\n',
        )

    def test_times_and_their_formats(self):
        text = read.read(timesheet())
        self.assertEqual(
            text,
            '## Sheet "May"\n\nFormats: D:D, C2:C6 [hh]:mm; A2:A4 dd.mm.yyyy; B2:B4 hh:mm\n\n'
            "row | A | B | C\n1 | Day | From | Hours\n2 | 2026-05-01 | 8:00 | 7:20\n"
            "3 | 2026-05-02 | 8:00 | 30:00\n4 | 2026-05-03 | 8:00 | 8:30:15\n"
            "6 |  |  | 45:50 (=SUM(C2:C5))\n",
        )
        many = BytesIO()
        with xlsxwriter.Workbook(many) as book:
            sheet = book.add_worksheet("A")
            for row in range(0, 60, 2):
                sheet.write_number(row, 0, 1, book.add_format({"num_format": "0.0"}))
        self.assertIn(", A39 0.0; and 10 more\n", read.read(many.getvalue()))

    def test_decks(self):
        text = read.read((SAMPLES / "sample.pptx").read_bytes())
        self.assertTrue(text.startswith("## Slide 1\n\nVýsledky 2026\n"))
        self.assertIn("Tržby vzrástli o 17 %\n  Najviac v štvrtom štvrťroku\n", text)
        self.assertIn("\nNotes: Spomenúť aj plán na rok 2027.\n", text)
        self.assertIn("Žltý kôň | 1 250 | 3 828 €\n", text)
        self.assertRegex(text, r"Chart:.*\n \| Q1 \| Q2")

    def test_pdf(self):
        text = read.read(pdf("Page one", "", "Page three"))
        self.assertEqual(
            text, "## Page 1\n\nPage one\n\n## Page 2\n\n[No text]\n\n## Page 3\n\nPage three\n"
        )
        # One that only forbids changes.
        self.assertIn("Secret plan", read.read(locked("")))

    def test_says_why_a_file_cannot_be_read(self):
        self.refused(locked("a"), "protected by a password")
        self.refused(pdf("", ""), "pictures without text")
        self.refused(b"%PDF-1.4 nothing", "damaged")
        self.refused(b"PK no archive", "damaged")
        self.refused(archive(a=b"1"), "It is an archive")
        self.refused(archive(word__document_xml=b"<a/>"), "damaged")

    def test_large_files_do_no_harm(self):
        self.refused(archive(word__document_xml=b"0" * (read.MAX_UNPACKED + 1)), "too large")

        with mock.patch.object(read, "MAX_SECONDS", 0.01):
            self.refused(pdf("a"), "too long")
        entities = '<!DOCTYPE a [<!ENTITY a "aaaaaaaaaa">' + "".join(
            f'<!ENTITY {b} "{f"&{a};" * 10}">'
            for a, b in zip("abcdefghi", "bcdefghij", strict=True)
        )
        bomb = f"{entities}]><a>&j;</a>".encode()
        self.refused(archive(word__document_xml=bomb), "damaged")

    def test_long_texts_are_cut(self):
        with mock.patch.object(read, "MAX_CHARS", 25):
            text = read.extract(pdf("Page one", "Page two"))
        self.assertEqual(text, "## Page 1\n\nPage one\n\n## P" + read.CUT)


if __name__ == "__main__":
    unittest.main()
