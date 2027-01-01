"""Changes a PowerPoint presentation in place. python-pptx keeps what it does not know."""

from collections.abc import Iterator
from copy import deepcopy
from io import BytesIO
from typing import Any

import pptx
from lxml import etree
from pptx.chart.data import CategoryChartData
from pptx.oxml.ns import qn
from pptx.text.text import _Paragraph

from . import deck as making
from .changes import (
    AddSlide,
    AddSlideRows,
    DeleteSlide,
    DeleteSlideRow,
    MoveSlide,
    ReplaceOnSlides,
    SetChart,
    SetItems,
    SetNotes,
    SetSlideRow,
)
from .matching import NotPossible, Piece, find_one, places, quote, swap
from .model import Item
from .read import line
from .text import add_runs, count, plain

T, BR, FLD, R = qn("a:t"), qn("a:br"), qn("a:fld"), qn("a:r")
RPR, PPR, END = qn("a:rPr"), qn("a:pPr"), qn("a:endParaRPr")
NAMED = {
    ReplaceOnSlides: "only_slide",
    AddSlide: "after_slide",
    MoveSlide: "moved_slide",
    DeleteSlide: "deleted_slide",
}


def edit(content: bytes, edits: list[Any]) -> tuple[list[str], bytes]:
    deck = pptx.Presentation(BytesIO(content))
    # As the numbers in all edits mean them.
    slides = list(deck.slides)
    ids = list(deck.slides._sldIdLst)
    # The last one that came after a slide, so that several stay in order.
    ends: dict[int, Any] = {}
    gone = [change.deleted_slide for change in edits if isinstance(change, DeleteSlide)]
    if len(set(gone)) < len(gone):
        raise NotPossible("A slide is deleted twice.")
    lines = [""] * len(edits)
    # Slides go at last, so that others can still come after them.
    order = sorted(enumerate(edits), key=lambda one: isinstance(one[1], DeleteSlide))
    for at, change in order:
        try:
            check_number(getattr(change, NAMED.get(type(change), "slide")), len(slides))
            if isinstance(change, MoveSlide):
                check_number(change.after_slide or None, len(slides))
                if change.moved_slide in gone:
                    raise NotPossible("The slide is also deleted.")
            lines[at] = f"- {apply(deck, slides, ids, ends, change)}"
        except NotPossible as reason:
            raise NotPossible(f"Edit {at + 1} ({change.type}): {reason}") from None
    buffer = BytesIO()
    deck.save(buffer)
    return lines, buffer.getvalue()


def check_number(number: int | None, slides: int) -> None:
    if number and number > slides:
        raise NotPossible(f"There is no slide {number}. The deck has {count(slides, 'slide')}.")


def apply(deck, slides: list, ids: list, ends: dict[int, Any], change: Any) -> str:
    match change:
        case ReplaceOnSlides():
            return replace(slides, change)
        case AddSlide():
            found = making.layouts(deck)
            try:
                making.add_slide(deck, found, change.new_slide)
            except KeyError as layout:
                raise NotPossible(
                    f"The deck has no layout for it ({layout.args[0]}), such as one with a title "
                    "and one content."
                ) from None
            put(deck, list(deck.slides._sldIdLst)[-1], change.after_slide, ids, ends)
            title = quote(plain(change.new_slide.title))
            return f"New slide {title} after slide {change.after_slide}"
        case MoveSlide():
            if change.moved_slide == change.after_slide:
                raise NotPossible("A slide cannot come after itself.")
            put(deck, ids[change.moved_slide - 1], change.after_slide, ids, ends)
            return f"Slide {change.moved_slide} moved after slide {change.after_slide}"
        case DeleteSlide():
            title = title_of(slides[change.deleted_slide - 1])
            delete(deck, slides, ids, change.deleted_slide)
            return f"Slide {change.deleted_slide} ({title}) deleted"
    slide = slides[change.slide - 1]
    place = f"Slide {change.slide}: "
    match change:
        case SetItems():
            return place + set_items(slide, change)
        case SetNotes():
            if not change.notes and not slide.has_notes_slide:
                return place + "it has no notes"
            frame = slide.notes_slide.notes_text_frame
            if frame is None:
                raise NotPossible("The page for notes of this slide has no place for a text.")
            frame.text = change.notes
            return place + ("new notes" if change.notes else "no notes any more")
        case SetSlideRow():
            _, row = find_row(slide, change.row)
            old = row_text(row)
            check_width(row, change.cells)
            for cell, text in zip(row.tc_lst, change.cells, strict=True):
                if " ".join(plain(text).split()) != cell_text(cell):
                    set_cell(cell, text)
            return place + f"the row {quote(old)} is now {quote(row_text(row))}"
        case AddSlideRows():
            return place + add_rows(slide, change)
        case DeleteSlideRow():
            shape, row = find_row(slide, change.deleted_row)
            if len(shape.table.rows) == 1:
                raise NotPossible("It is the only row of its table.")
            check_joined(row)
            old = row_text(row)
            shape.height = max(shape.height - row.h, 0)
            row.getparent().remove(row)
            return place + f"the row {quote(old)} is deleted"
        case SetChart():
            return place + set_chart(slide, change)
    raise TypeError(change)


# Slides


def put(deck, moved, after: int, ids: list, ends: dict[int, Any]) -> None:
    all_ids = deck.slides._sldIdLst
    if after == 0:
        if 0 in ends:
            ends[0].addnext(moved)
        else:
            all_ids.insert(0, moved)
    else:
        last = ends.get(after)
        if last is moved:
            return
        (ids[after - 1] if last is None else last).addnext(moved)
    ends[after] = moved


def title_of(slide) -> str:
    title = slide.shapes.title
    text = "" if title is None else title.text_frame.text
    return quote(text) if text.strip() else "without a title"


def delete(deck, slides: list, ids: list, number: int) -> None:
    own = ids[number - 1]
    if len(deck.slides._sldIdLst) == 1:
        raise NotPossible("It is the only slide.")
    part = slides[number - 1].part
    for other, slide in enumerate(slides, 1):
        linked = any(
            not relation.is_external and relation.target_part is part
            for relation in slide.part.rels.values()
        )
        # Otherwise the deleted slide would still be in the file.
        if other != number and ids[other - 1].getparent() is not None and linked:
            raise NotPossible(f"Slide {other} has a link to it, which would be broken.")
    slide_id, relation = own.get("id"), own.rId
    for entry in list(deck.element.iter()):
        name = etree.QName(entry).localname if isinstance(entry.tag, str) else ""
        # Groups of slides, and presentations of only some of them.
        in_group = name == "sldId" and entry is not own and entry.get("id") == slide_id
        if in_group or (name == "sld" and entry.get(qn("r:id")) == relation):
            entry.getparent().remove(entry)
    own.getparent().remove(own)
    deck.part.drop_rel(relation)


# Texts


def pieces(source) -> list[Piece]:
    out: list[Piece] = []
    for child in source:
        if child.tag in (R, FLD):
            text = child.find(T)
            if text is not None:
                # Such as the number of the slide, which is not ours to change.
                out.append((text if child.tag == R else None, text.text or ""))
        elif child.tag == BR:
            out.append((None, "\n"))
    return out


def write(element, text: str) -> None:
    element.text = text


def frames(slide) -> Iterator[Any]:
    """All texts of a slide, also those in tables, and its notes."""
    yield from slide.shapes._spTree.iter(qn("a:p"))
    if slide.has_notes_slide and (notes := slide.notes_slide.notes_text_frame):
        yield from notes._txBody.iter(qn("a:p"))


def replace(slides: list, change: ReplaceOnSlides) -> str:
    new = plain(change.replace)
    only = change.only_slide
    chosen = slides if only is None else [slides[only - 1]]
    texts = [pieces(one) for slide in chosen for one in frames(slide)]
    found = sum(len(places(one, change.find)) for one in texts)
    if not found:
        raise NotPossible(
            f"{quote(change.find)} is not there. Copy the text exactly from the file, "
            "from one line."
        )
    if only is not None and found > 1:
        raise NotPossible(
            f"{quote(change.find)} is there {found} times. Use more of the text around it."
        )
    for one in texts:
        swap(one, change.find, new, write)
    where = "in the deck" if only is None else f"on slide {only}"
    return f"{quote(change.find)} replaced with {quote(new)}, {count(found, 'time')} {where}"


def shapes_in(shapes) -> Iterator[Any]:
    for shape in shapes:
        if hasattr(shape, "shapes"):
            yield from shapes_in(shape.shapes)
        else:
            yield shape


def look_of(paragraphs: list[Any]) -> Any:
    """The properties of most of the text."""
    runs = [run for one in paragraphs for run in one.findall(R) if run.find(RPR) is not None]
    longest = max(runs, key=lambda run: len(run.findtext(T) or ""), default=None)
    return None if longest is None else longest.find(RPR)


def check_plain(paragraphs: list[Any]) -> None:
    for one in paragraphs:
        kinds = {child.tag for child in one}
        links = one.find(f".//{qn('a:hlinkClick')}")
        if kinds - {R, PPR, BR, END} or links is not None:
            raise NotPossible(
                "The text has a link, a field or a formula, which would be lost. Use replace_text "
                "for the words that change."
            )


def fill(paragraph, text: str, look: Any) -> None:
    """A new text instead of the old one."""
    for child in list(paragraph):
        if child.tag in (R, BR, FLD):
            paragraph.remove(child)
    end = paragraph.find(END)
    add_runs(_Paragraph(paragraph, None), " ".join(text.split()))
    for run in paragraph.findall(R):
        marks = run.find(RPR)
        if look is not None:
            own = deepcopy(look)
            if marks is not None:
                own.attrib.update({key: marks.get(key) for key in ("b", "i") if marks.get(key)})
                run.remove(marks)
            run.insert(0, own)
    if end is not None:
        paragraph.append(end)


def set_items(slide, change: SetItems) -> str:
    texts = []
    for shape in shapes_in(slide.shapes):
        if getattr(shape, "has_text_frame", False):
            # As the model has read it.
            lines = [one.text for one in shape.text_frame.paragraphs if one.text.strip()]
            texts += [(first, shape) for first in lines[:1]]
    shape = find_one(change.old_text, texts, "text box")
    body = shape.text_frame._txBody
    old = body.findall(qn("a:p"))
    check_plain(old)
    levels: dict[int, list[Any]] = {}
    for one in old:
        if "".join(text for _, text in pieces(one)).strip():
            layout = one.find(PPR)
            level = 0 if layout is None else int(layout.get("lvl", 0))
            levels.setdefault(level, []).append(one)
    last = old[-1]
    for item in change.items:
        new = new_paragraph(body, levels, item)
        last.addnext(new)
        last = new
    for one in old:
        body.remove(one)
    return f"{quote(change.old_text)} and what followed is now {count(len(change.items), 'line')}"


def new_paragraph(body, levels: dict[int, list[Any]], item: Item) -> Any:
    model = levels.get(item.level) or levels[min(levels)]
    new = body.makeelement(qn("a:p"), {})
    layout = model[0].find(PPR)
    if layout is not None:
        new.append(deepcopy(layout))
    fill(new, item.text, look_of(model))
    if item.level not in levels:
        _Paragraph(new, None).level = item.level
    return new


# Tables


def cell_text(cell) -> str:
    texts = ["".join(text for _, text in pieces(one)) for one in cell.iter(qn("a:p"))]
    return " ".join(" ".join(texts).split())


def row_text(row) -> str:
    return line(cell_text(cell) for cell in row.tc_lst)


def find_row(slide, text: str) -> tuple[Any, Any]:
    tables = [shape for shape in shapes_in(slide.shapes) if getattr(shape, "has_table", False)]
    all_rows = [
        (row_text(row), (shape, row)) for shape in tables for row in shape.table._tbl.tr_lst
    ]
    return find_one(text, all_rows, "row")


def check_width(row, texts: list[str]) -> None:
    if len(row.tc_lst) != len(texts):
        raise NotPossible(
            f"The row has {count(len(row.tc_lst), 'cell')}, but {len(texts)} were given."
        )


def check_joined(row) -> None:
    for cell in row.tc_lst:
        if int(cell.get("rowSpan", 1)) > 1 or cell.get("vMerge") in ("1", "true"):
            raise NotPossible("Its cells are joined with those of other rows.")


def set_cell(cell, text: str) -> None:
    all_paragraphs = list(cell.iter(qn("a:p")))
    check_plain(all_paragraphs)
    look = look_of(all_paragraphs)
    if look is None:
        end = all_paragraphs[0].find(END)
        if end is not None:
            look = deepcopy(end)
            look.tag = RPR
    for one in all_paragraphs[1:]:
        one.getparent().remove(one)
    fill(all_paragraphs[0], text, look)


def add_rows(slide, change: AddSlideRows) -> str:
    shape, row = find_row(slide, change.after_row)
    for texts in change.rows:
        check_width(row, texts)
    all_rows = shape.table._tbl.tr_lst
    # New rows should not look like the header.
    is_first = all_rows[0] is row and shape.table.first_row and len(all_rows) > 1
    model = all_rows[1] if is_first else row
    check_joined(model)
    for texts in reversed(change.rows):
        new = deepcopy(model)
        for own in [own for own in new.iter() if etree.QName(own).localname == "rowId"]:
            own.set("val", str(new_row_id(shape.table._tbl)))
        for cell, text in zip(new.tc_lst, texts, strict=True):
            for link in list(cell.iter(qn("a:hlinkClick"))):
                link.getparent().remove(link)
            set_cell(cell, text)
        row.addnext(new)
        shape.height += model.h
    added = count(len(change.rows), "row")
    return f"{added} added after {quote(row_text(row))}. The table is higher now"


def new_row_id(table) -> int:
    used = [int(one.get("val")) for one in table.iter() if etree.QName(one).localname == "rowId"]
    return max(used, default=0) % 4_294_967_295 + 1


# Charts


def set_chart(slide, change: SetChart) -> str:
    charts = [
        shape.chart for shape in shapes_in(slide.shapes) if getattr(shape, "has_chart", False)
    ]
    if len(charts) != 1:
        raise NotPossible(f"The slide has {count(len(charts), 'chart')}, not one.")
    [chart] = charts
    try:
        kind = chart.chart_type.name if len(list(chart.plots)) == 1 else ""
    except NotImplementedError:
        kind = ""
    if not kind or kind.startswith(("XY", "BUBBLE")):
        raise NotPossible("This kind of chart cannot be changed.")
    if kind.startswith("PIE") and len(change.series) > 1:
        raise NotPossible("A pie has only one series.")
    data = CategoryChartData(number_format=number_format(chart))
    data.categories = [plain(category) for category in change.categories]
    for series in change.series:
        data.add_series(series.name, series.values)
    chart.replace_data(data)
    return (
        f"the chart has {count(len(change.series), 'series', 'series')} with "
        f"{count(len(change.categories), 'value')} now"
    )


def number_format(chart) -> str:
    found = next(chart._chartSpace.iter(qn("c:formatCode")), None)
    return "General" if found is None or not found.text else found.text
