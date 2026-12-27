# Documents: Python or Rust

A trial for [issue #3](https://github.com/vildibald/llama-chat/issues/3). Both sides make the same workbook, document and deck from [`input/`](input); the results are in [`output/`](output).

## Decision

**Python for all three formats**, as one MCP server.

| Format | Python | Rust | Better |
|---|---|---|---|
| xlsx | XlsxWriter 3.3 | rust_xlsxwriter 0.107 | Equal |
| docx | python-docx 1.2 | docx-rs 0.4 | Python |
| pptx | python-pptx 1.0 | deckwright 0.1, ppt-rs 0.2 | Python |

A tie goes to Python: a second runtime for workbooks alone is not worth it. The chat only sees MCP tools, so it does not depend on this choice.

## What was found

Checked by eye in LibreOffice 26.2 (`make pictures`) and by the tests. **Microsoft Office was not available**, so the samples should be opened in Word, Excel and PowerPoint once.

### xlsx

- Both write the same workbook: styles, number formats, formulas, frozen header, filter and a chart.
- Neither calculates. By default both store 0 as the result of every formula, and LibreOffice shows those zeros. An empty result makes it calculate, which both sides now do.
- Text that starts with `=` must stay text, so formulas have a field of their own in the input.

### docx

- **python-docx** comes with the styles of Word (headings, lists, tables), can start from a template and sets the title of the file. Two things need a few lines on the XML below it: a list that counts from one again, and a table header that repeats on every page.
- **docx-rs** renders well too, and new lists are easy. But every style has to be written by hand, it cannot start from a template that a designer made, and it cannot set the title of the file.

### pptx

- **python-pptx** writes real title and text placeholders, notes, and charts whose data can be edited. Its own template is 4:3, so the layouts are stretched to 16:9 here. A template of our own would be better.
- **deckwright** gives the same result, with editable charts. But it only has an empty layout, so it needs a template from elsewhere; here it gets the one of python-pptx. At version 0.1.1 it is the one to look at again if Python should ever go.
- **ppt-rs** is out. LibreOffice cannot open its decks with charts, because the XML of the charts is invalid: the axes are inside of the bars, there is a stray letter between elements, and all points have the index 0. It also has no call for a subtitle, made a 4:3 deck, and does not compile without its default features unless `pdf-native` is on.

## For the server

- The input is described by the models in [`python/docgen/model.py`](python/docgen/model.py). They reject unknown fields and wrong lengths before anything is rendered, and can give the schemas of the tools.
- The files are 10 to 50 KB, far below the limits in [the MCP client](../../docs/mcp-client.md).

## Run it

`make samples` writes the files again, `make pictures` turns them into pictures, `make lint` and `make test` check the code.
