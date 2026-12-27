from io import BytesIO

import docx
from docx.oxml.ns import qn
from docx.shared import Cm

from .model import Document, Heading, ItemList, Paragraph, Table


def render(source: Document) -> bytes:
    document = docx.Document()
    document.core_properties.title = source.title
    section = document.sections[0]
    section.page_width, section.page_height = Cm(21), Cm(29.7)
    document.add_paragraph(source.title, style="Title")
    if source.subtitle:
        document.add_paragraph(source.subtitle, style="Subtitle")
    for block in source.blocks:
        match block:
            case Heading():
                document.add_heading(block.text, block.level)
            case Paragraph():
                paragraph = document.add_paragraph()
                for run in block.runs:
                    added = paragraph.add_run(run.text)
                    added.bold, added.italic = run.bold or None, run.italic or None
            case ItemList(type="bullets"):
                for item in block.items:
                    document.add_paragraph(item, style="List Bullet")
            case ItemList():
                number = restart_numbering(document)
                for item in block.items:
                    paragraph = document.add_paragraph(item, style="List Number")
                    properties = paragraph._p.get_or_add_pPr().get_or_add_numPr()
                    properties.get_or_add_ilvl().val = 0
                    properties.get_or_add_numId().val = number
            case Table():
                add_table(document, block)
    buffer = BytesIO()
    document.save(buffer)
    return buffer.getvalue()


def restart_numbering(document) -> int:
    """python-docx has no call for this: without it, all numbered lists count on."""
    style = document.styles["List Number"].element
    used = style.pPr.numPr.numId.val
    numbering = document.part.numbering_part.element
    abstract = numbering.num_having_numId(used).abstractNumId.val
    added = numbering.add_num(abstract)
    added.add_lvlOverride(ilvl=0).add_startOverride(1)
    return added.numId


def add_table(document, source: Table) -> None:
    table = document.add_table(rows=1, cols=len(source.header), style="Light Grid Accent 1")
    for cell, text in zip(table.rows[0].cells, source.header, strict=True):
        cell.text = text
    # The header again on every page; there is no call for this either.
    properties = table.rows[0]._tr.get_or_add_trPr()
    properties.append(properties.makeelement(qn("w:tblHeader"), {}))
    for row in source.rows:
        for cell, text in zip(table.add_row().cells, row, strict=True):
            cell.text = text
