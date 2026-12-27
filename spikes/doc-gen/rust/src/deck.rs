use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deck {
    pub title: String,
    pub slides: Vec<Slide>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Slide {
    Title {
        title: String,
        subtitle: Option<String>,
    },
    Bullets {
        title: String,
        items: Vec<Item>,
        notes: Option<String>,
    },
    Chart {
        title: String,
        kind: Kind,
        categories: Vec<String>,
        series: Vec<Series>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub text: String,
    #[serde(default)]
    pub level: u8,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Column,
    Line,
    Pie,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Series {
    pub name: String,
    pub values: Vec<f64>,
}
