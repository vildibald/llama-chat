use std::io::Cursor;

use anyhow::ensure;
use docx_rs::{
    AbstractNumbering, Docx, IndentLevel, Level, LevelJc, LevelText, LineSpacing, NumberFormat,
    Numbering, NumberingId, Paragraph, Run, RunFonts, Shading, ShdType, SpecialIndentType, Start,
    Style, StyleType, Table, TableCell, TableRow, WidthType,
};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    // docx-rs cannot write it to the properties of the file.
    title: String,
    subtitle: Option<String>,
    blocks: Vec<Block>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Block {
    Heading {
        level: usize,
        text: String,
    },
    Paragraph {
        runs: Vec<Span>,
    },
    Bullets {
        items: Vec<String>,
    },
    Numbered {
        items: Vec<String>,
    },
    Table {
        header: Vec<String>,
        rows: Vec<Vec<String>>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Span {
    text: String,
    #[serde(default)]
    bold: bool,
    #[serde(default)]
    italic: bool,
}

const BULLETS: usize = 2;
const NUMBERS: usize = 3;
/// Width of the text on A4, in twentieths of a point.
const WIDTH: usize = 9026;

pub fn render(source: &Document) -> anyhow::Result<Vec<u8>> {
    let mut docx = Docx::new()
        .page_size(11906, 16838)
        .default_fonts(
            RunFonts::new()
                .ascii("Calibri")
                .hi_ansi("Calibri")
                .cs("Calibri"),
        )
        .default_size(22)
        .add_abstract_numbering(list(BULLETS, "bullet", "•"))
        .add_abstract_numbering(list(NUMBERS, "decimal", "%1."))
        .add_numbering(Numbering::new(BULLETS, BULLETS));
    for style in styles() {
        docx = docx.add_style(style);
    }
    docx = docx.add_paragraph(styled("Title", &source.title));
    if let Some(subtitle) = &source.subtitle {
        docx = docx.add_paragraph(styled("Subtitle", subtitle));
    }
    let mut number = NUMBERS;
    for block in &source.blocks {
        docx = match block {
            Block::Heading { level, text } => {
                ensure!((1..=3).contains(level), "headings have the levels 1 to 3");
                docx.add_paragraph(styled(&format!("Heading{level}"), text))
            }
            Block::Paragraph { runs } => docx.add_paragraph(runs.iter().fold(
                Paragraph::new().line_spacing(LineSpacing::new().after(160)),
                |paragraph, span| {
                    let mut run = Run::new().add_text(&span.text);
                    if span.bold {
                        run = run.bold();
                    }
                    if span.italic {
                        run = run.italic();
                    }
                    paragraph.add_run(run)
                },
            )),
            Block::Bullets { items } => add_list(docx, items, BULLETS),
            Block::Numbered { items } => {
                number += 1;
                // A definition of its own for each list, so that it starts at one.
                let docx = docx
                    .add_abstract_numbering(list(number, "decimal", "%1."))
                    .add_numbering(Numbering::new(number, number));
                add_list(docx, items, number)
            }
            Block::Table { header, rows } => docx.add_table(table(header, rows)?),
        };
    }
    let mut buffer = Cursor::new(Vec::new());
    docx.build().pack(&mut buffer)?;
    Ok(buffer.into_inner())
}

/// docx-rs has no styles of its own, so everything that Word users expect is defined here.
fn styles() -> Vec<Style> {
    let style = |id: &str, name: &str, size: usize, before: u32| {
        Style::new(id, StyleType::Paragraph)
            .name(name)
            .based_on("Normal")
            .next("Normal")
            .q_format(true)
            .size(size)
            .color("1F4E79")
            .line_spacing(LineSpacing::new().before(before).after(120))
    };
    vec![
        style("Title", "Title", 52, 0),
        style("Subtitle", "Subtitle", 26, 0).italic(),
        style("Heading1", "heading 1", 32, 360)
            .bold()
            .outline_lvl(0),
        style("Heading2", "heading 2", 26, 240)
            .bold()
            .outline_lvl(1),
        style("Heading3", "heading 3", 24, 200)
            .bold()
            .outline_lvl(2),
    ]
}

fn styled(style: &str, text: &str) -> Paragraph {
    Paragraph::new()
        .add_run(Run::new().add_text(text))
        .style(style)
}

fn list(id: usize, format: &str, text: &str) -> AbstractNumbering {
    let level = Level::new(
        0,
        Start::new(1),
        NumberFormat::new(format),
        LevelText::new(text),
        LevelJc::new("left"),
    );
    let hanging = Some(SpecialIndentType::Hanging(360));
    AbstractNumbering::new(id).add_level(level.indent(Some(720), hanging, None, None))
}

fn add_list(docx: Docx, items: &[String], number: usize) -> Docx {
    items.iter().fold(docx, |docx, item| {
        docx.add_paragraph(
            Paragraph::new()
                .add_run(Run::new().add_text(item))
                .numbering(NumberingId::new(number), IndentLevel::new(0)),
        )
    })
}

fn table(header: &[String], rows: &[Vec<String>]) -> anyhow::Result<Table> {
    ensure!(
        rows.iter().all(|row| row.len() == header.len()),
        "every row needs as many cells as the header"
    );
    let width = WIDTH / header.len().max(1);
    let row = |cells: &[String], header: bool| {
        let cells = cells.iter().map(|text| {
            let run = Run::new().add_text(text);
            let cell = TableCell::new().width(width, WidthType::Dxa);
            if header {
                let fill = Shading::new()
                    .shd_type(ShdType::Clear)
                    .color("auto")
                    .fill("1F4E79");
                cell.shading(fill)
                    .add_paragraph(Paragraph::new().add_run(run.bold().color("FFFFFF")))
            } else {
                cell.add_paragraph(Paragraph::new().add_run(run))
            }
        });
        TableRow::new(cells.collect())
    };
    let mut all = vec![row(header, true)];
    all.extend(rows.iter().map(|cells| row(cells, false)));
    Ok(Table::new(all)
        .set_grid(vec![width; header.len()])
        .width(WIDTH, WidthType::Dxa))
}
