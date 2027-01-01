from copy import deepcopy
from io import BytesIO
from pathlib import Path

import docx
from docx.opc.constants import RELATIONSHIP_TYPE
from docx.oxml import parse_xml
from docx.oxml.ns import nsdecls, qn
from docx.shared import Cm, Pt, RGBColor
from lxml import etree

from .model import Block, Document, Heading, Item, ItemList, Paragraph, Table
from .text import add_runs, count, plain, short

ACCENT = "1F4E79"
BULLETS = ["List Bullet", "List Bullet 2"]
NUMBERS = ["List Number", "List Number 2"]
STYLES = ["Title", "Subtitle", "Heading 1", "Heading 2", "Heading 3", *BULLETS, *NUMBERS]


def neutral():
    """The template of python-docx on A4, with one font and one color."""
    document = docx.Document()
    section = document.sections[0]
    section.page_width, section.page_height = Cm(21), Cm(29.7)
    section.left_margin = section.right_margin = Cm(2.5)
    for name in ["Normal", *STYLES]:
        style = document.styles[name]
        fonts = style.element.get_or_add_rPr().get_or_add_rFonts()
        fonts.attrib.clear()
        for kind in ("ascii", "hAnsi", "cs", "eastAsia"):
            fonts.set(qn(f"w:{kind}"), "Calibri")
        if name.startswith(("Title", "Heading")):
            style.font.color.rgb = RGBColor.from_string(ACCENT)
    document.styles["Normal"].font.size = Pt(11)
    for name in BULLETS + NUMBERS:
        # Otherwise the space depends on whether the level changes.
        style = document.styles[name]
        for contextual in style.element.pPr.findall(qn("w:contextualSpacing")):
            style.element.pPr.remove(contextual)
        style.paragraph_format.space_after = Pt(4)
    document.styles["Title"].font.size = Pt(26)
    document.styles["Subtitle"].font.color.rgb = RGBColor(0x59, 0x59, 0x59)
    return document


def load(path: Path | None):
    """The template without its content. Its headers, footers and styles stay."""
    if path is None:
        return neutral()
    document = docx.Document(str(path))
    body = document.element.body
    for element in list(body):
        if element.tag != qn("w:sectPr"):
            body.remove(element)
    return document


def problems(document) -> list[str]:
    """What a template lacks. Word only saves styles that were used once."""
    names = {style.name for style in document.styles}
    out = [f"the style {name!r} is missing" for name in STYLES if name not in names]
    for name in BULLETS + NUMBERS:
        if name in names and number_of(document, name) is None:
            out.append(f"the style {name!r} has no bullets or numbers")
    return out


def number_of(document, style: str) -> int | None:
    path = "/".join(qn(name) for name in ("w:pPr", "w:numPr", "w:numId"))
    found = document.styles[style].element.find(path)
    return None if found is None else found.val


def accent(document) -> str:
    """The first accent color of the theme, for the headers of tables."""
    try:
        theme = document.part.part_related_by(RELATIONSHIP_TYPE.THEME)
        names = {"a": "http://schemas.openxmlformats.org/drawingml/2006/main"}
        color = etree.fromstring(theme.blob).find(".//a:accent1/a:srgbClr", names)
        return ACCENT if color is None else color.get("val")
    except KeyError:
        return ACCENT


def render(source: Document, template: Path | None = None) -> bytes:
    document = load(template)
    color = accent(document) if template else ACCENT
    document.core_properties.title = source.title
    document.core_properties.author = ""
    document.core_properties.comments = ""
    document.add_paragraph(plain(source.title), style="Title")
    if source.subtitle:
        document.add_paragraph(plain(source.subtitle), style="Subtitle")
    add_blocks(document, source.blocks, color)
    buffer = BytesIO()
    document.save(buffer)
    return buffer.getvalue()


def add_blocks(document, blocks: list[Block], color: str, names: dict[str, str] | None = None):
    """At the end. `names` has the styles that the document calls differently."""
    styles = {name: (names or {}).get(name, name) for name in STYLES}
    for block in blocks:
        match block:
            case Heading():
                paragraph = document.add_paragraph(
                    plain(block.text), styles[f"Heading {block.level}"]
                )
                if block.new_page:
                    paragraph.paragraph_format.page_break_before = True
            case Paragraph():
                add_runs(document.add_paragraph(), block.text)
            case ItemList(type="bullets"):
                for item in block.items:
                    add_runs(document.add_paragraph(style=styles[BULLETS[item.level]]), item.text)
            case ItemList():
                add_numbered(document, block.items, [styles[name] for name in NUMBERS])
            case Table():
                add_table(document, block, color)


def add_numbered(document, items: list[Item], styles: list[str]) -> None:
    numbers = [restart_numbering(document, styles[0]), None]
    for item in items:
        if item.level == 0:
            numbers[1] = None
        elif numbers[1] is None:
            numbers[1] = restart_numbering(document, styles[1])
        paragraph = document.add_paragraph(style=styles[item.level])
        number, level = numbers[item.level]
        properties = paragraph._p.get_or_add_pPr().get_or_add_numPr()
        properties.get_or_add_ilvl().val = level
        properties.get_or_add_numId().val = number
        add_runs(paragraph, item.text)


def restart_numbering(document, name: str) -> tuple[int, int]:
    """python-docx has no call for this: without it, all numbered lists count on."""
    level = document.styles[name].element.pPr.numPr.ilvl
    level = 0 if level is None else level.val
    numbering = document.part.numbering_part.element
    abstract = numbering.num_having_numId(number_of(document, name)).abstractNumId.val
    added = numbering.add_num(abstract)
    added.add_lvlOverride(ilvl=level).add_startOverride(1)
    return added.numId, level


def add_table(document, source: Table, color: str) -> None:
    """Formatted here, because templates often have no styles for tables."""
    table = document.add_table(rows=1, cols=len(source.header))
    line = 'w:val="single" w:sz="4" w:space="0" w:color="BFBFBF"'
    # Word wants the borders before what python-docx has written.
    table._tbl.tblPr.find(qn("w:tblLook")).addprevious(
        parse_xml(
            f"<w:tblBorders {nsdecls('w')}><w:top {line}/><w:bottom {line}/>"
            f"<w:insideH {line}/></w:tblBorders>"
        )
    )
    shade = parse_xml(f'<w:shd {nsdecls("w")} w:val="clear" w:color="auto" w:fill="{color}"/>')
    for cell, text in zip(table.rows[0].cells, source.header, strict=True):
        run = cell.paragraphs[0].add_run(plain(text))
        run.bold, run.font.color.rgb = True, RGBColor(0xFF, 0xFF, 0xFF)
        cell._tc.get_or_add_tcPr().append(deepcopy(shade))
    # The header again on every page; there is no call for this either.
    properties = table.rows[0]._tr.get_or_add_trPr()
    properties.append(properties.makeelement(qn("w:tblHeader"), {}))
    for row in source.rows:
        for cell, text in zip(table.add_row().cells, row, strict=True):
            add_runs(cell.paragraphs[0], text)
    for row in table._tbl.tr_lst:
        properties = row.get_or_add_trPr()
        properties.insert(0, properties.makeelement(qn("w:cantSplit"), {}))
    for paragraph in table._tbl.iter(qn("w:p")):
        paragraph.get_or_add_pPr().append(
            parse_xml(f'<w:spacing {nsdecls("w")} w:before="60" w:after="60"/>')
        )
    # Otherwise text or another table follows without a gap.
    document.add_paragraph()


def outline(source: Document) -> list[str]:
    lines, others = [], []

    def flush() -> None:
        if others:
            lines.append("  " + ", ".join(others))
            others.clear()

    for block in source.blocks:
        match block:
            case Heading():
                flush()
                page = " (new page)" if block.new_page else ""
                lines.append(f"{'#' * block.level} {short(block.text)}{page}")
            case Paragraph():
                others.append("paragraph")
            case ItemList():
                others.append(f"list of {count(len(block.items), 'item')}")
            case Table():
                others.append(f"table with {count(len(block.rows), 'row')}")
    flush()
    return lines
