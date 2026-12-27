use anyhow::{Context, ensure};
use rust_xlsxwriter::{
    Chart, ChartType, Color, DocProperties, ExcelDateTime, Format, FormatBorder, Workbook as File,
    Worksheet, utility::column_number_to_name,
};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workbook {
    title: String,
    sheets: Vec<Sheet>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sheet {
    name: String,
    columns: Vec<Column>,
    rows: Vec<Vec<Cell>>,
    #[serde(default)]
    totals: Vec<String>,
    chart: Option<SheetChart>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Column {
    header: String,
    #[serde(default)]
    format: Kind,
    width: f64,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Kind {
    #[default]
    Text,
    Integer,
    Currency,
    Percent,
    Date,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Cell {
    Formula { formula: String },
    Number(f64),
    Text(String),
    Empty,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SheetChart {
    title: String,
    categories: String,
    series: Vec<String>,
}

impl Kind {
    fn style(self) -> Format {
        match self {
            Self::Text => Format::new(),
            Self::Integer => Format::new().set_num_format("#,##0"),
            Self::Currency => Format::new().set_num_format("#,##0.00 [$€-41B]"),
            Self::Percent => Format::new().set_num_format("0.0%"),
            Self::Date => Format::new().set_num_format("yyyy-mm-dd"),
        }
    }
}

impl Sheet {
    fn index(&self, header: &str) -> anyhow::Result<u16> {
        let index = self
            .columns
            .iter()
            .position(|column| column.header == header);
        Ok(u16::try_from(
            index.with_context(|| format!("no column {header}"))?,
        )?)
    }
}

pub fn render(source: &Workbook) -> anyhow::Result<Vec<u8>> {
    let mut book = File::new();
    book.set_properties(&DocProperties::new().set_title(&source.title));
    for sheet in &source.sheets {
        write_sheet(book.add_worksheet(), sheet)?;
    }
    Ok(book.save_to_buffer()?)
}

fn write_sheet(sheet: &mut Worksheet, source: &Sheet) -> anyhow::Result<()> {
    sheet.set_name(&source.name)?;
    // Otherwise the file claims that every result is 0, which LibreOffice believes.
    sheet.set_formula_result_default("");
    let header = Format::new()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color("#1F4E79")
        .set_border(FormatBorder::Thin);
    let last = u32::try_from(source.rows.len())?;
    for (x, column) in (0_u16..).zip(&source.columns) {
        let style = column.format.style();
        sheet.set_column_width(x, column.width)?;
        sheet.write_string_with_format(0, x, &column.header, &header)?;
        for (y, row) in (1_u32..).zip(&source.rows) {
            ensure!(
                row.len() == source.columns.len(),
                "row {y} has the wrong length"
            );
            match &row[usize::from(x)] {
                Cell::Formula { formula } => {
                    sheet.write_formula_with_format(y, x, formula.as_str(), &style)?
                }
                Cell::Text(text) if column.format == Kind::Date => {
                    let date = ExcelDateTime::parse_from_str(text)?;
                    sheet.write_datetime_with_format(y, x, &date, &style)?
                }
                Cell::Text(text) => sheet.write_string_with_format(y, x, text, &style)?,
                Cell::Number(number) => sheet.write_number_with_format(y, x, *number, &style)?,
                Cell::Empty => sheet.write_blank(y, x, &style)?,
            };
        }
        if !source.totals.is_empty() {
            let total = style
                .set_bold()
                .set_border_top(FormatBorder::Thin)
                .set_background_color("#DDEBF7");
            if source.totals.contains(&column.header) {
                let letter = column_number_to_name(x);
                let sum = format!("=SUM({letter}2:{letter}{})", last + 1);
                sheet.write_formula_with_format(last + 1, x, sum.as_str(), &total)?;
            } else {
                sheet.write_blank(last + 1, x, &total)?;
            }
        }
    }
    sheet.set_freeze_panes(1, 0)?;
    sheet.autofilter(0, 0, last, u16::try_from(source.columns.len())? - 1)?;
    sheet.set_print_fit_to_pages(1, 0);
    if let Some(wanted) = &source.chart {
        let mut chart = Chart::new(ChartType::Column);
        let categories = source.index(&wanted.categories)?;
        let name = source.name.as_str();
        for series in &wanted.series {
            let x = source.index(series)?;
            chart
                .add_series()
                .set_name((name, 0, x))
                .set_categories((name, 1, categories, last, categories))
                .set_values((name, 1, x, last, x));
        }
        chart.title().set_name(&wanted.title);
        sheet.insert_chart(last + 3, 0, &chart)?;
    }
    Ok(())
}
