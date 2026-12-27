from io import BytesIO

import pptx
from pptx.chart.data import CategoryChartData
from pptx.enum.chart import XL_CHART_TYPE, XL_LEGEND_POSITION
from pptx.util import Inches

from .model import BulletSlide, ChartSlide, Deck, TitleSlide

KINDS = {
    "column": XL_CHART_TYPE.COLUMN_CLUSTERED,
    "line": XL_CHART_TYPE.LINE_MARKERS,
    "pie": XL_CHART_TYPE.PIE,
}
# Layouts of the template in python-pptx.
TITLE, CONTENT = 0, 1


def template():
    """The template of python-pptx, which is 4:3, stretched to 16:9."""
    deck = pptx.Presentation()
    width = Inches(13.333)
    factor = width / deck.slide_width
    deck.slide_width = width
    master = deck.slide_master
    for shapes in [master.shapes, *(layout.shapes for layout in master.slide_layouts)]:
        for shape in shapes:
            # Others inherit their place.
            if shape._element.spPr.xfrm is not None:
                shape.left, shape.width = int(shape.left * factor), int(shape.width * factor)
    return deck


def render(source: Deck) -> bytes:
    deck = template()
    deck.core_properties.title = source.title
    for content in source.slides:
        layout = TITLE if isinstance(content, TitleSlide) else CONTENT
        slide = deck.slides.add_slide(deck.slide_layouts[layout])
        slide.shapes.title.text = content.title
        body = slide.placeholders[1]
        match content:
            case TitleSlide():
                if content.subtitle:
                    body.text = content.subtitle
                else:
                    body._element.getparent().remove(body._element)
            case BulletSlide():
                frame = body.text_frame
                for index, item in enumerate(content.items):
                    paragraph = frame.add_paragraph() if index else frame.paragraphs[0]
                    paragraph.text, paragraph.level = item.text, item.level
                if content.notes:
                    slide.notes_slide.notes_text_frame.text = content.notes
            case ChartSlide():
                add_chart(slide, body, content)
    buffer = BytesIO()
    deck.save(buffer)
    return buffer.getvalue()


def add_chart(slide, body, source: ChartSlide) -> None:
    data = CategoryChartData()
    data.categories = source.categories
    for series in source.series:
        data.add_series(series.name, series.values)
    place = body.left, body.top, body.width, body.height
    body._element.getparent().remove(body._element)
    chart = slide.shapes.add_chart(KINDS[source.kind], *place, data).chart
    chart.has_title = False
    chart.has_legend = True
    chart.legend.position = XL_LEGEND_POSITION.BOTTOM
    chart.legend.include_in_layout = False
    if source.kind == "pie":
        chart.plots[0].has_data_labels = True
