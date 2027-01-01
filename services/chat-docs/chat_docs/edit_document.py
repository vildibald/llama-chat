"""Changes a Word document in place. python-docx keeps what it does not know."""

from collections.abc import Iterator
from copy import deepcopy
from io import BytesIO
from typing import Any

import docx
from docx.opc.constants import CONTENT_TYPE, RELATIONSHIP_TYPE
from docx.opc.packuri import PackURI
from docx.oxml import parse_xml
from docx.oxml.ns import nsdecls, qn
from docx.parts.numbering import NumberingPart
from docx.text.paragraph import Paragraph
from lxml import etree

from . import document as making
from .changes import (
    AddTableRows,
    DeleteBlocks,
    DeleteTableRow,
    InsertBlocks,
    ReplaceText,
    RewriteParagraph,
    SetTableRow,
)
from .matching import NotPossible, Piece, find_one, places, quote, swap
from .model import Heading, ItemList
from .read import SKIPPED, cell_text, cells, line, paragraph
from .text import add_runs, count, plain

MC = "{http://schemas.openxmlformats.org/markup-compatibility/2006}"
FALLBACK = f"{MC}Fallback"
P, TR, TBL, TC, PPR, RPR = (qn(f"w:{name}") for name in ("p", "tr", "tbl", "tc", "pPr", "rPr"))
RELATION = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}"
SPACE = "{http://www.w3.org/XML/1998/namespace}space"
# What a paragraph can have without losing something when it gets a new text.
SIMPLE = {PPR, *(qn(f"w:{name}") for name in ("r", "proofErr", "bookmarkStart", "bookmarkEnd"))}
SIMPLE_RUN = {
    RPR,
    *(qn(f"w:{name}") for name in ("t", "tab", "cr", "lastRenderedPageBreak", "softHyphen")),
    qn("w:noBreakHyphen"),
}
# Halves that need their other half.
PAIRS = {"bookmark": "w:id", "commentRange": "w:id", "moveFromRange": "w:id", "moveToRange": "w:id"}


def edit(content: bytes, edits: list[Any]) -> tuple[list[str], bytes]:
    document = docx.Document(BytesIO(content))
    lines = []
    for number, change in enumerate(edits, 1):
        try:
            lines.append(f"- {apply(document, change)}")
        except NotPossible as reason:
            raise NotPossible(f"Edit {number} ({change.type}): {reason}") from None
    buffer = BytesIO()
    document.save(buffer)
    return lines, buffer.getvalue()


def apply(document, change: Any) -> str:
    body = document.element.body
    match change:
        case ReplaceText():
            return replace(document, change)
        case RewriteParagraph():
            found = find_one(change.paragraph, paragraphs(body), "paragraph")
            old = paragraph(found)
            rewrite(found, change.new_text)
            return f"{quote(old)} is now {quote(plain(change.new_text))}"
        case InsertBlocks():
            insert(document, change)
            where = "at the end" if change.after is None else f"after {quote(change.after)}"
            return f"{count(len(change.blocks), 'block')} added {where}"
        case DeleteBlocks():
            return delete(document, change)
        case SetTableRow():
            row = find_one(change.row, rows(body), "row")
            old = row_text(row)
            set_row(row, change.cells)
            return f"The row {quote(old)} is now {quote(row_text(row))}"
        case AddTableRows():
            row = find_one(change.after_row, rows(body), "row")
            add_rows(row, change.rows)
            return f"{count(len(change.rows), 'row')} added after {quote(row_text(row))}"
        case DeleteTableRow():
            row = find_one(change.deleted_row, rows(body), "row")
            old = row_text(row)
            delete_row(row)
            drop_parts(document, [row])
            return f"The row {quote(old)} is deleted"
    raise TypeError(change)


# Finding


def paragraphs(parent) -> Iterator[tuple[str, Any]]:
    """Also those in tables, but not in text boxes."""
    for child in parent:
        if child.tag == P:
            yield paragraph(child), child
        elif child.tag not in SKIPPED:
            yield from paragraphs(child)


def top(parent) -> Iterator[Any]:
    """Paragraphs and tables, in order. A field for a form can be around them."""
    for child in parent:
        if child.tag in (P, TBL):
            yield child
        elif child.tag not in SKIPPED:
            yield from top(child)


def rows(body) -> Iterator[tuple[str, Any]]:
    for block in top(body):
        if block.tag == TBL:
            for row in block.iter(TR):
                if next(row.iterancestors(TBL)) is block:
                    yield row_text(row), row


def row_text(row) -> str:
    return line(cell_text(cell, {}) for cell in cells(row))


# Texts


def pieces(source) -> list[Piece]:
    """Like `paragraph` in `read`, but text boxes are on their own."""
    out: list[Piece] = []
    for child in source:
        if child.tag == qn("w:t"):
            out.append((child, child.text or ""))
        elif child.tag == qn("w:tab"):
            out.append((None, "\t"))
        elif child.tag in (qn("w:br"), qn("w:cr")):
            out.append((None, "\n"))
        elif child.tag not in SKIPPED and child.tag != P:
            out += pieces(child)
    return out


def write(element, text: str) -> None:
    element.text = text
    element.set(SPACE, "preserve")


def replace(document, change: ReplaceText) -> str:
    new = plain(change.replace)
    body = document.element.body
    if not change.everywhere:
        found = sum(len(places(pieces(one), change.find)) for one in visible(body))
        if found != 1:
            raise NotPossible(wrong_count(change.find, found, "set everywhere to true"))
    total = 0
    for root in parts(document) if change.everywhere else [body]:
        for one in visible(root):
            total += swap(pieces(one), change.find, new, write)
        # The same content once more, for old programs.
        for copy in root.iter(FALLBACK):
            for one in copy.iter(P):
                swap(pieces(one), change.find, new, write)
    if not total:
        raise NotPossible(wrong_count(change.find, 0, ""))
    return f"{quote(change.find)} replaced with {quote(new)}, {count(total, 'time')}"


def wrong_count(find: str, found: int, way: str) -> str:
    if found:
        return (
            f"{quote(find)} is there {found} times. Use more of the text around it, or {way} to "
            "replace all."
        )
    return (
        f"{quote(find)} is not there. Copy the text exactly from the file, from one paragraph or "
        "line."
    )


def visible(root) -> Iterator[Any]:
    for one in root.iter(P):
        if next(one.iterancestors(FALLBACK), None) is None:
            yield one


def parts(document) -> Iterator[Any]:
    """The body, headers, footers and notes."""
    yield document.element.body
    seen = set()
    for relation in document.part.rels.values():
        kinds = (
            RELATIONSHIP_TYPE.HEADER,
            RELATIONSHIP_TYPE.FOOTER,
            RELATIONSHIP_TYPE.FOOTNOTES,
            RELATIONSHIP_TYPE.ENDNOTES,
        )
        if relation.reltype not in kinds or relation.target_part.partname in seen:
            continue
        part = relation.target_part
        seen.add(part.partname)
        if hasattr(part, "element"):
            yield part.element
        else:
            # python-docx does not know notes.
            tree = parse_xml(part.blob)
            yield tree
            part._blob = etree.tostring(
                tree, xml_declaration=True, encoding="UTF-8", standalone=True
            )


def rewrite(target, text: str) -> None:
    """A new text with the look of most of the old one."""
    for child in target:
        ends = child.findall(f".//{qn('w:br')}")
        is_plain = all(inner.tag in SIMPLE_RUN or inner in ends for inner in child)
        if (
            child.tag not in SIMPLE
            or (child.tag == qn("w:r") and not is_plain)
            or any(end.get(qn("w:type"), "textWrapping") != "textWrapping" for end in ends)
        ):
            raise NotPossible(
                "The paragraph has more than text, such as a picture, a link, a field, a comment "
                "or a tracked change, which would be lost. Use replace_text for the words that "
                "change."
            )
    runs = target.findall(qn("w:r"))
    longest = max(runs, key=lambda run: len(paragraph(run)), default=None)
    look = None if longest is None else longest.find(RPR)
    for run in runs:
        target.remove(run)
    new = Paragraph(target, None)
    add_runs(new, text)
    if look is None:
        return
    for run in target.findall(qn("w:r")):
        marks = run.find(RPR)
        own = deepcopy(look)
        for mark in [] if marks is None else list(marks):
            for old in own.findall(mark.tag):
                own.remove(old)
            # Bold and italic come after the style and the font.
            at = sum(child.tag in (qn("w:rStyle"), qn("w:rFonts"), qn("w:b")) for child in own)
            own.insert(at, mark)
        if marks is not None:
            run.remove(marks)
        run.insert(0, own)


# Blocks


def insert(document, change: InsertBlocks) -> None:
    body = document.element.body
    anchor = None
    if change.after is not None:
        blocks = list(top(body))
        texts = [(paragraph(block), block) for block in blocks if block.tag == P]
        try:
            anchor = find_one(change.after, texts, "paragraph")
        except NotPossible as reason:
            try:
                row = find_one(change.after, rows(body), "row")
            except NotPossible:
                raise reason from None
            anchor = list(row.iterancestors(TBL))[-1]
    names = add_styles(document, change.blocks)
    before = set(body)
    making.add_blocks(document, change.blocks, making.accent(document), names)
    if anchor is None:
        return
    for block in [block for block in body if block not in before]:
        anchor.addnext(block)
        anchor = block


def delete(document, change: DeleteBlocks) -> str:
    body = document.element.body
    blocks = list(top(body))
    texts = [(paragraph(block), at) for at, block in enumerate(blocks) if block.tag == P]
    first = find_one(change.first, texts, "paragraph")
    last = first
    if change.last != change.first:
        last = find_one(change.last, texts, "paragraph")
    if last < first:
        raise NotPossible("The last paragraph is before the first one.")
    gone = blocks[first : last + 1]
    if any(next(block.iter(qn("w:sectPr")), None) is not None for block in gone):
        raise NotPossible("A section ends there, with its own page layout, which would be lost.")
    fields = {"begin": 0, "end": 0}
    for block in gone:
        for mark in block.iter(qn("w:fldChar")):
            kind = mark.get(qn("w:fldCharType"))
            if kind in fields:
                fields[kind] += 1
    if fields["begin"] != fields["end"]:
        raise NotPossible(
            "A field begins or ends there, such as a table of contents. Delete all of it or "
            "nothing."
        )
    for block in gone:
        block.getparent().remove(block)
    drop_parts(document, gone)
    remove_halves(body)
    if next(top(body), None) is None:
        body.insert(0, body.makeelement(P, {}))
    return f"{count(len(gone), 'paragraph or table', 'paragraphs and tables')} deleted, from " + (
        quote(paragraph(gone[0]))
    )


def drop_parts(document, gone: list[Any]) -> None:
    """Pictures and others that only the deleted content has used should not stay in the file."""
    relations = {
        value
        for block in gone
        for element in block.iter()
        for key, value in element.attrib.items()
        if key.startswith(RELATION)
    }
    for element in document.element.iter():
        relations -= {value for key, value in element.attrib.items() if key.startswith(RELATION)}
    for number in relations & document.part.rels.keys():
        del document.part.rels[number]


def remove_halves(body) -> None:
    for pair, key in PAIRS.items():
        starts = {mark.get(qn(key)): mark for mark in body.iter(qn(f"w:{pair}Start"))}
        ends = {mark.get(qn(key)): mark for mark in body.iter(qn(f"w:{pair}End"))}
        for number in starts.keys() ^ ends.keys():
            mark = starts.get(number, ends.get(number))
            mark.getparent().remove(mark)


def add_styles(document, blocks: list[Any]) -> dict[str, str]:
    """Adds the styles that are missing, because Word only saves those that were used. Returns other
    names for those that are there, but are no lists."""
    needed = {f"Heading {block.level}" for block in blocks if isinstance(block, Heading)}
    for block in blocks:
        if isinstance(block, ItemList):
            kind = making.BULLETS if block.type == "bullets" else making.NUMBERS
            needed |= {kind[0], *(kind[item.level] for item in block.items)}
    there = {style.name for style in document.styles}
    names: dict[str, str] = {}
    source = None
    for name in sorted(needed):
        is_list = name in making.BULLETS + making.NUMBERS
        if name in there and not (is_list and making.number_of(document, name) is None):
            continue
        source = source or making.neutral()
        if name in there:
            names[name] = f"{name} (chat)"
            if names[name] in there:
                continue
        copy_style(source, document, name, names.get(name, name), is_list)
    return names


def copy_style(source, document, name: str, new: str, is_list: bool) -> None:
    style = deepcopy(source.styles[name].element)
    known = {one.get(qn("w:styleId")) for one in document.styles.element}
    style_id = new.replace(" ", "").replace("(", "").replace(")", "")
    while style_id in known:
        style_id += "1"
    style.set(qn("w:styleId"), style_id)
    style.find(qn("w:name")).set(qn("w:val"), new.replace("Heading", "heading"))
    for child in list(style):
        if child.tag in {qn(f"w:{tag}") for tag in ("basedOn", "next", "link")}:
            style.remove(child)
    normal = next(
        (
            one.get(qn("w:styleId"))
            for one in document.styles.element.findall(qn("w:style"))
            if one.get(qn("w:type")) == "paragraph" and one.get(qn("w:default")) in ("1", "true")
        ),
        None,
    )
    if normal:
        based = style.makeelement(qn("w:basedOn"), {qn("w:val"): normal})
        style.find(qn("w:name")).addnext(based)
    # With the letters of the document.
    for fonts in list(style.iter(qn("w:rFonts"))):
        fonts.getparent().remove(fonts)
    document.styles.element.append(style)
    if is_list:
        path = "/".join(qn(tag) for tag in ("w:pPr", "w:numPr", "w:numId"))
        style.find(path).set(qn("w:val"), str(copy_numbering(source, document, name, style_id)))


def copy_numbering(source, document, name: str, style_id: str) -> int:
    old = source.part.numbering_part.element
    number = old.num_having_numId(making.number_of(source, name)).abstractNumId.val
    [abstract] = (
        one
        for one in old.findall(qn("w:abstractNum"))
        if one.get(qn("w:abstractNumId")) == str(number)
    )
    abstract = deepcopy(abstract)
    for child in list(abstract):
        if child.tag in (qn("w:nsid"), qn("w:tmpl")):
            abstract.remove(child)
    for link in abstract.iter(qn("w:pStyle")):
        link.set(qn("w:val"), style_id)
    numbering = the_numbering(document)
    there = numbering.findall(qn("w:abstractNum"))
    new = max((int(one.get(qn("w:abstractNumId"))) for one in there), default=-1) + 1
    abstract.set(qn("w:abstractNumId"), str(new))
    if there:
        there[-1].addnext(abstract)
    else:
        # Before the numbers, but pictures for bullets come first.
        pictures = len(numbering.findall(qn("w:numPicBullet")))
        numbering.insert(pictures, abstract)
    return numbering.add_num(new).numId


def the_numbering(document):
    for relation in document.part.rels.values():
        if relation.reltype == RELATIONSHIP_TYPE.NUMBERING:
            return relation.target_part.element
    element = parse_xml(f"<w:numbering {nsdecls('w')}/>")
    part = NumberingPart(
        PackURI("/word/numbering.xml"), CONTENT_TYPE.WML_NUMBERING, element, document.part.package
    )
    document.part.relate_to(part, RELATIONSHIP_TYPE.NUMBERING)
    return element


# Tables


def set_row(row, texts: list[str]) -> None:
    own = list(cells(row))
    check_width(own, texts)
    for cell, text in zip(own, texts, strict=True):
        if " ".join(plain(text).split()) != cell_text(cell, {}):
            set_cell(cell, text)


def set_cell(cell, text: str) -> None:
    content = [child for child in cell if child.tag != qn("w:tcPr")]
    filled = [child for child in content if child.tag != P or paragraph(child).strip()]
    if len(filled) > 1 or (filled and filled[0].tag != P):
        raise NotPossible(
            f"The cell {quote(cell_text(cell, {}))} has several paragraphs. Use replace_text or "
            "rewrite_paragraph for it."
        )
    target = filled[0] if filled else next(child for child in content if child.tag == P)
    rewrite(target, text)


def add_rows(row, new: list[list[str]]) -> None:
    after = row.getnext()
    is_header = row.find(f"{qn('w:trPr')}/{qn('w:tblHeader')}") is not None
    # New rows should not look like the header.
    model = after if is_header and after is not None and after.tag == TR else row
    for texts in new:
        check_width(list(cells(row)), texts)
    own = list(cells(model))
    if len(own) != len(new[0]) or next(model.iter(qn("w:vMerge")), None) is not None:
        raise NotPossible("The cells there are joined with others, so no rows can be added.")
    for texts in reversed(new):
        added = deepcopy(model)
        for element in added.iter():
            for key in [key for key in element.attrib if key.endswith(("}paraId", "}textId"))]:
                del element.attrib[key]
        for mark in added.findall(f"{qn('w:trPr')}/{qn('w:tblHeader')}"):
            mark.getparent().remove(mark)
        for cell, text in zip(cells(added), texts, strict=True):
            empty(cell)
            rewrite(next(cell.iter(P)), text)
        row.addnext(added)


def empty(cell) -> None:
    """One paragraph, with the look of the first one."""
    first = next(cell.iter(P))
    runs = [run for run in first.iter(qn("w:r")) if run.find(RPR) is not None]
    look = None if not runs else deepcopy(runs[0].find(RPR))
    layout = first.find(PPR)
    new = cell.makeelement(P, {})
    if layout is not None:
        new.append(deepcopy(layout))
    if look is not None:
        run = new.makeelement(qn("w:r"), {})
        run.append(look)
        new.append(run)
    for child in list(cell):
        if child.tag != qn("w:tcPr"):
            cell.remove(child)
    cell.append(new)


def delete_row(row) -> None:
    table = next(row.iterancestors(TBL))
    if sum(next(other.iterancestors(TBL)) is table for other in table.iter(TR)) == 1:
        raise NotPossible("It is the only row of its table.")
    if next(row.iter(qn("w:vMerge")), None) is not None:
        raise NotPossible("Its cells are joined with those of other rows.")
    row.getparent().remove(row)
    remove_halves(list(table.iterancestors())[-1])


def check_width(own: list[Any], texts: list[str]) -> None:
    if len(own) != len(texts):
        raise NotPossible(f"The row has {count(len(own), 'cell')}, but {len(texts)} were given.")
