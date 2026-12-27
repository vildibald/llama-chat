use ppt_rs::{
    ChartBuilder, ChartSeries, ChartType, SlideLayout,
    generator::{SlideContent, create_pptx_with_content},
};

use crate::deck::{Deck, Kind, Slide};

pub fn render(source: &Deck) -> anyhow::Result<Vec<u8>> {
    let slides = source
        .slides
        .iter()
        .map(slide)
        .collect::<anyhow::Result<_>>()?;
    Ok(create_pptx_with_content(&source.title, slides)?)
}

fn slide(source: &Slide) -> anyhow::Result<SlideContent> {
    Ok(match source {
        Slide::Title { title, subtitle } => {
            let slide = SlideContent::new(title).with_layout(SlideLayout::CenteredTitle);
            match subtitle {
                Some(subtitle) => slide.add_bullet(subtitle),
                None => slide,
            }
        }
        Slide::Bullets {
            title,
            items,
            notes,
        } => {
            let mut slide = SlideContent::new(title);
            for item in items {
                slide = if item.level == 0 {
                    slide.add_bullet(&item.text)
                } else {
                    slide.add_sub_bullet(&item.text)
                };
            }
            match notes {
                Some(notes) => slide.notes(notes),
                None => slide,
            }
        }
        Slide::Chart {
            title,
            kind,
            categories,
            series,
        } => {
            let kind = match kind {
                Kind::Column => ChartType::Bar,
                Kind::Line => ChartType::LineMarkers,
                Kind::Pie => ChartType::Pie,
            };
            let mut chart = ChartBuilder::new(title, kind)
                .categories(categories.iter().map(String::as_str).collect())
                .position(457_200, 1_600_200)
                .size(8_229_600, 4_525_963);
            for series in series {
                chart = chart.add_series(ChartSeries::new(&series.name, series.values.clone()));
            }
            SlideContent::new(title)
                .with_layout(SlideLayout::TitleOnly)
                .add_chart(chart.build()?)
        }
    })
}
