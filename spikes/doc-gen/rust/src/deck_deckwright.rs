//! deckwright only has an empty layout of its own, so it gets the template of python-pptx.

use std::path::Path;

use anyhow::Context;
use deckwright::{
    Limits,
    builder::compile_slide,
    chart::{Chart, ChartKind, Series},
    deck::{CoreProperties, Deck as File},
    model::{
        Object, ObjectKind, Paragraph, ParagraphProperties, Placeholder, Properties,
        Slide as Content, TextBody, TextRun, Transform,
    },
    units::Emu,
};

use crate::deck::{Deck, Kind, Slide};

pub fn render(source: &Deck, template: &Path) -> anyhow::Result<Vec<u8>> {
    let mut file = File::open(template, Limits::default())?;
    file.set_core_properties(&CoreProperties {
        title: Some(source.title.clone()),
        ..CoreProperties::default()
    })?;
    for slide in &source.slides {
        let layout = match slide {
            Slide::Title { .. } => "Title Slide",
            Slide::Bullets { .. } => "Title and Content",
            Slide::Chart { .. } => "Title Only",
        };
        let (layout, _) = file
            .layouts()
            .into_iter()
            .find(|(_, name)| name == layout)
            .with_context(|| format!("the template has no layout {layout}"))?;
        let part = file.add_slide(&layout)?;
        let objects = match slide {
            Slide::Title { title, subtitle } => {
                let mut objects = vec![text(2, "ctrTitle", None, [(title.as_str(), 0)])];
                if let Some(subtitle) = subtitle {
                    objects.push(text(3, "subTitle", Some(1), [(subtitle.as_str(), 0)]));
                }
                objects
            }
            Slide::Bullets {
                title,
                items,
                notes,
            } => {
                if let Some(notes) = notes {
                    file.set_notes(&part, notes)?;
                }
                let items = items.iter().map(|item| (item.text.as_str(), item.level));
                vec![
                    text(2, "title", None, [(title.as_str(), 0)]),
                    text(3, "obj", Some(1), items),
                ]
            }
            Slide::Chart {
                title,
                kind,
                categories,
                series,
            } => {
                let chart = Chart {
                    kind: match kind {
                        Kind::Column => ChartKind::Column,
                        Kind::Line => ChartKind::Line,
                        Kind::Pie => ChartKind::Pie,
                    },
                    title: None,
                    categories: categories.clone(),
                    series: series
                        .iter()
                        .map(|series| Series {
                            name: series.name.clone(),
                            values: series.values.clone(),
                            x_values: None,
                            color: None,
                        })
                        .collect(),
                    legend: Some("b".to_owned()),
                    data_labels: matches!(kind, Kind::Pie),
                    stacked: false,
                };
                let relationship = file.add_chart(&part, &chart)?;
                let transform = Transform {
                    x: Emu(609_600),
                    y: Emu(1_600_200),
                    width: Emu(10_972_800),
                    height: Emu(4_525_963),
                    rotation: None,
                    flip_h: false,
                    flip_v: false,
                    child: None,
                };
                vec![
                    text(2, "title", None, [(title.as_str(), 0)]),
                    object(
                        3,
                        "Chart",
                        ObjectKind::Chart {
                            transform,
                            relationship,
                        },
                    ),
                ]
            }
        };
        let content = Content {
            objects,
            background: None,
        };
        file.set_slide(&part, compile_slide(&content)?)?;
    }
    Ok(file.into_package().to_bytes()?)
}

fn object(id: u32, name: &str, kind: ObjectKind) -> Object {
    Object {
        key: name.to_owned(),
        id,
        name: name.to_owned(),
        morph_name: None,
        description: None,
        hyperlink: None,
        kind,
    }
}

fn text<'a>(
    id: u32,
    placeholder: &str,
    index: Option<u32>,
    lines: impl IntoIterator<Item = (&'a str, u8)>,
) -> Object {
    let paragraphs = lines.into_iter().map(|(text, level)| Paragraph {
        properties: (level > 0).then(|| ParagraphProperties {
            level: Some(level),
            ..ParagraphProperties::default()
        }),
        runs: vec![TextRun {
            text: text.to_owned(),
            style: None,
            field: None,
            hyperlink: None,
        }],
        end_style: None,
    });
    let kind = ObjectKind::Shape {
        textbox: false,
        lock_no_group: true,
        placeholder: Some(Placeholder {
            kind: placeholder.to_owned(),
            index,
            size: None,
        }),
        properties: Properties::default(),
        style: None,
        text: Some(TextBody {
            paragraphs: paragraphs.collect(),
            ..TextBody::default()
        }),
    };
    object(id, placeholder, kind)
}
