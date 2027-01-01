from io import BytesIO
from pathlib import Path

import pptx
from lxml import etree
from pptx.chart.data import CategoryChartData
from pptx.dml.color import RGBColor
from pptx.enum.chart import XL_CHART_TYPE, XL_LABEL_POSITION, XL_LEGEND_POSITION
from pptx.enum.shapes import MSO_SHAPE, PP_PLACEHOLDER
from pptx.enum.text import MSO_ANCHOR
from pptx.opc.constants import RELATIONSHIP_TYPE
from pptx.oxml.ns import qn
from pptx.util import Inches, Pt

from .model import BulletSlide, ChartSlide, ColumnSlide, Deck, Item, TableSlide, TitleSlide
from .text import add_runs, count, plain, short

KINDS = {
    "column": XL_CHART_TYPE.COLUMN_CLUSTERED,
    "line": XL_CHART_TYPE.LINE_MARKERS,
    "pie": XL_CHART_TYPE.PIE,
}
ACCENT = "1F4E79"
COLORS = [ACCENT, "C55A11", "5B8C5A", "8064A2", "BF9000", "7F7F7F"]
TITLES = (PP_PLACEHOLDER.TITLE, PP_PLACEHOLDER.CENTER_TITLE)
# On most layouts, and never filled here.
EXTRAS = (PP_PLACEHOLDER.DATE, PP_PLACEHOLDER.FOOTER, PP_PLACEHOLDER.SLIDE_NUMBER)


def neutral():
    """The template of python-pptx in 16:9, with other colors, sizes and places."""
    deck = pptx.Presentation()
    deck.slide_width = Inches(13.333)
    master = deck.slide_master
    theme = master.part.part_related_by(RELATIONSHIP_TYPE.THEME)
    tree = etree.fromstring(theme.blob)
    for number, color in enumerate(COLORS, 1):
        [accent] = tree.iter(qn(f"a:accent{number}"))
        accent[:] = [accent.makeelement(qn("a:srgbClr"), {"val": color})]
    theme._blob = etree.tostring(tree, xml_declaration=True, encoding="UTF-8", standalone=True)

    left, width = Inches(0.75), Inches(11.833)
    top, height = Inches(1.65), Inches(5.0)
    title = master.placeholders[0]
    title.left, title.top, title.width, title.height = left, Inches(0.45), width, Inches(1.0)
    title.text_frame.vertical_anchor = MSO_ANCHOR.MIDDLE
    body = master.placeholders[1]
    body.left, body.top, body.width, body.height = left, top, width, height
    styles = master.element.find(qn("p:txStyles"))
    set_style(styles.find(qn("p:titleStyle")), [30], bold=True, color=ACCENT)
    set_style(styles.find(qn("p:bodyStyle")), [22, 18])

    first, two = layouts(deck)["title"], layouts(deck)["columns"]
    for shape in first.placeholders:
        if shape.placeholder_format.type in TITLES:
            shape.left, shape.top, shape.width, shape.height = left, Inches(2.3), width, Inches(1.6)
            shape.text_frame.vertical_anchor = MSO_ANCHOR.BOTTOM
        elif shape.placeholder_format.type == PP_PLACEHOLDER.SUBTITLE:
            shape.left, shape.top, shape.width, shape.height = left, Inches(4.2), width, Inches(1.2)
            for paragraph in shape._element.iter(qn("a:lvl1pPr")):
                paragraph.set("algn", "l")
    half = Inches(5.7)
    for shape, place in zip(contents(two), (left, left + width - half), strict=True):
        shape.left, shape.top, shape.width, shape.height = place, top, half, height
        for size in shape._element.iter(qn("a:defRPr")):
            size.attrib.pop("sz", None)
    # A line below the title of the first slide.
    slide = deck.slides.add_slide(first)
    place = left + Inches(0.1), Inches(4.02), Inches(1.6), Inches(0.06)
    bar = slide.shapes.add_shape(MSO_SHAPE.RECTANGLE, *place)
    # The style brings a shadow.
    bar._element.remove(bar._element.find(qn("p:style")))
    bar.fill.solid()
    bar.fill.fore_color.rgb = RGBColor.from_string(ACCENT)
    bar.line.fill.background()
    bar._element.nvSpPr.cNvPr.set("id", str(max(shape.shape_id for shape in first.shapes) + 1))
    first.shapes._spTree.append(bar._element)
    remove_slides(deck)
    return deck


def set_style(style, sizes: list[int], bold: bool = False, color: str | None = None) -> None:
    for level, size in enumerate(sizes, 1):
        properties = style.find(qn(f"a:lvl{level}pPr"))
        properties.set("algn", "l")
        text = properties.find(qn("a:defRPr"))
        text.set("sz", str(size * 100))
        if bold:
            text.set("b", "1")
        if color:
            for fill in text.findall(qn("a:solidFill")):
                fill[:] = [fill.makeelement(qn("a:srgbClr"), {"val": color})]


def load(path: Path | None):
    """The template without its slides."""
    if path is None:
        return neutral()
    deck = pptx.Presentation(str(path))
    remove_slides(deck)
    return deck


def remove_slides(deck) -> None:
    """python-pptx has no call for this. Slides without a relation are not saved."""
    slides = deck.slides._sldIdLst
    for slide in list(slides):
        deck.part.drop_rel(slide.rId)
        slides.remove(slide)
    # Groups of slides, which would refer to the removed ones.
    for extension in deck.element.iter(qn("p:ext")):
        if any(etree.QName(child).localname == "sectionLst" for child in extension):
            extension.getparent().remove(extension)
            break


def contents(layout) -> list:
    """The places for content, from left to right."""
    known = (*TITLES, PP_PLACEHOLDER.SUBTITLE, *EXTRAS)
    found = [shape for shape in layout.placeholders if shape.placeholder_format.type not in known]
    return sorted(found, key=lambda shape: shape.left or 0)


def layouts(deck) -> dict:
    """Finds them by their placeholders, because the names depend on the language."""
    found = {}
    for layout in deck.slide_layouts:
        kinds = [shape.placeholder_format.type for shape in layout.placeholders]
        if not any(kind in TITLES for kind in kinds):
            continue
        content = [shape.placeholder_format.type for shape in contents(layout)]
        if PP_PLACEHOLDER.SUBTITLE in kinds and not content:
            found.setdefault("title", layout)
        elif content == [PP_PLACEHOLDER.OBJECT]:
            found.setdefault("content", layout)
        elif content == [PP_PLACEHOLDER.OBJECT] * 2:
            found.setdefault("columns", layout)
    return found


def problems(deck) -> list[str]:
    needed = {
        "title": "a title and a subtitle",
        "content": "a title and one content",
        "columns": "a title and two contents",
    }
    found = layouts(deck)
    return [f"no layout has exactly {parts}" for name, parts in needed.items() if name not in found]


def render(source: Deck, template: Path | None = None) -> bytes:
    deck = load(template)
    found = layouts(deck)
    deck.core_properties.title = source.title
    deck.core_properties.author = ""
    for content in source.slides:
        add_slide(deck, found, content)
    buffer = BytesIO()
    deck.save(buffer)
    return buffer.getvalue()


def add_slide(deck, found: dict, content):
    """At the end. `found` has the layouts."""
    match content:
        case TitleSlide():
            name = "title"
        case ColumnSlide():
            name = "columns"
        case _:
            name = "content"
    slide = deck.slides.add_slide(found[name])
    slide.shapes.title.text = plain(content.title)
    match content:
        case TitleSlide():
            [body] = (
                shape
                for shape in slide.placeholders
                if shape.placeholder_format.type == PP_PLACEHOLDER.SUBTITLE
            )
            if content.subtitle:
                body.text = plain(content.subtitle)
            else:
                body._element.getparent().remove(body._element)
        case BulletSlide():
            add_items(contents(slide)[0], content.items)
        case ColumnSlide():
            left, right = contents(slide)
            add_items(left, content.left)
            add_items(right, content.right)
        case TableSlide():
            add_table(slide, content)
        case ChartSlide():
            add_chart(slide, content)
    if content.notes:
        slide.notes_slide.notes_text_frame.text = content.notes
    return slide


def add_items(body, items: list[Item]) -> None:
    frame = body.text_frame
    for index, item in enumerate(items):
        paragraph = frame.add_paragraph() if index else frame.paragraphs[0]
        paragraph.level = item.level
        add_runs(paragraph, " ".join(item.text.split()))


def take_place(slide) -> tuple[int, int, int, int]:
    """Removes the placeholder for content, and returns where it was."""
    [body] = contents(slide)
    place = body.left, body.top, body.width, body.height
    body._element.getparent().remove(body._element)
    return place


def add_table(slide, source: TableSlide) -> None:
    left, top, width, _ = take_place(slide)
    rows = len(source.rows) + 1
    size = left, top, width, Inches(0.42) * rows
    table = slide.shapes.add_table(rows, len(source.header), *size).table
    for y, row in enumerate([source.header, *source.rows]):
        for x, text in enumerate(row):
            paragraph = table.cell(y, x).text_frame.paragraphs[0]
            add_runs(paragraph, " ".join(text.split()))
            for run in paragraph.runs:
                run.font.size = Pt(16)
                if y == 0:
                    run.font.bold = True


def add_chart(slide, source: ChartSlide) -> None:
    data = CategoryChartData()
    data.categories = [plain(category) for category in source.categories]
    for series in source.series:
        data.add_series(series.name, series.values)
    chart = slide.shapes.add_chart(KINDS[source.kind], *take_place(slide), data).chart
    chart.font.size = Pt(14)
    chart.has_title = False
    is_pie = source.kind == "pie"
    if not is_pie:
        lines = chart.value_axis.major_gridlines.format.line
        lines.color.rgb = RGBColor(0xD9, 0xD9, 0xD9)
    chart.has_legend = is_pie or len(source.series) > 1
    if chart.has_legend:
        chart.legend.position = XL_LEGEND_POSITION.BOTTOM
        chart.legend.include_in_layout = False
    if is_pie:
        plot = chart.plots[0]
        plot.has_data_labels = True
        plot.data_labels.show_percentage = True
        plot.data_labels.show_value = False
        # White letters are only visible on the pie. Programs may put them beside it otherwise.
        plot.data_labels.position = XL_LABEL_POSITION.CENTER
        plot.data_labels.font.size = Pt(14)
        plot.data_labels.font.color.rgb = RGBColor(0xFF, 0xFF, 0xFF)


def outline(source: Deck) -> list[str]:
    lines = []
    for number, slide in enumerate(source.slides, 1):
        match slide:
            case TitleSlide():
                detail = "title"
            case BulletSlide():
                detail = count(len(slide.items), "item")
            case ColumnSlide():
                detail = f"two columns, {len(slide.left)} and {count(len(slide.right), 'item')}"
            case TableSlide():
                detail = f"table with {count(len(slide.rows), 'row')}"
            case ChartSlide():
                detail = f"{slide.kind} chart"
        lines.append(f"{number}. {short(slide.title)} ({detail})")
    return lines
