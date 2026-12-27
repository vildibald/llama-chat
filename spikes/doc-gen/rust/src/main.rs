//! Usage: `doc-gen INPUT_DIR OUTPUT_DIR TEMPLATE_PPTX`

mod deck;
mod deck_deckwright;
mod deck_ppt_rs;
mod document;
mod workbook;

use std::{env, fs, path::PathBuf};

use anyhow::Context;

fn main() -> anyhow::Result<()> {
    let mut args = env::args_os().skip(1).map(PathBuf::from);
    let mut path = || args.next().context("three paths are needed");
    let (input, output, template) = (path()?, path()?, path()?);

    let source = fs::read(input.join("workbook.json"))?;
    let file = workbook::render(&serde_json::from_slice(&source)?)?;
    fs::write(output.join("workbook.xlsx"), file)?;

    let source = fs::read(input.join("document.json"))?;
    let file = document::render(&serde_json::from_slice(&source)?)?;
    fs::write(output.join("document.docx"), file)?;

    let source = serde_json::from_slice(&fs::read(input.join("deck.json"))?)?;
    fs::write(
        output.join("deck-ppt-rs.pptx"),
        deck_ppt_rs::render(&source)?,
    )?;
    let file = deck_deckwright::render(&source, &template)?;
    fs::write(output.join("deck-deckwright.pptx"), file)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_wrong_input() {
        let unknown = r#"{"title": "a", "sheets": [], "color": "red"}"#;
        assert!(serde_json::from_str::<workbook::Workbook>(unknown).is_err());
        let block = r#"{"title": "a", "blocks": [{"type": "picture"}]}"#;
        assert!(serde_json::from_str::<document::Document>(block).is_err());
        let slide = r#"{"title": "a", "slides": [{"type": "title"}]}"#;
        assert!(serde_json::from_str::<deck::Deck>(slide).is_err());

        let short = r#"{"title": "a", "sheets": [{"name": "a", "columns": [{"header": "a", "width": 9}], "rows": [[]]}]}"#;
        let short = serde_json::from_str(short).expect("the schema cannot express it");
        assert!(workbook::render(&short).is_err());
    }
}
