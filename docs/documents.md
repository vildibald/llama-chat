# Office documents

`services/chat-docs` is an MCP server that makes and changes Excel, Word and PowerPoint files. The model writes the content, and the server takes care of the look. The user gets the file as a download in the chat. It also reads the PDF and Office files that users [attach](chat.md#files).

| Tool | Content |
|---|---|
| `create_xlsx` | Sheets with typed columns, formulas, sums, a filter, and column, line or pie charts |
| `create_docx` | Headings, paragraphs, bulleted and numbered lists, tables, new pages |
| `create_pptx` | Slides with a title, bullets, two columns, a table or a chart, and notes for the speaker |
| `edit_xlsx` | Sets cells, adds and deletes rows, adds, renames and deletes sheets |
| `edit_docx` | Replaces text, rewrites, inserts and deletes paragraphs, lists and tables, and changes rows of tables |
| `edit_pptx` | Replaces text, items, notes, rows of tables and the numbers of charts, and adds, moves and deletes slides |
| `read_xlsx` | Shows number formats, colors, widths, joined and hidden cells, filters, rules, comments and names |
| `read_docx` | Shows styles, page sizes, headers, footers, comments and notes |
| `read_pptx` | Shows layouts, and the place and size of everything on a slide |

The model gets these tools together with the [skills](skills.md) `xlsx`, `docx` and `pptx` for new files, and `edit-xlsx`, `edit-docx` and `edit-pptx` for changes. `read-xlsx`, `read-docx` and `read-pptx` are for a closer look at a file, also at one that the model has made.

## Changing a file

Attach a file, or take one that the model has made in the conversation, and say what should be different. You get a new file, and the old one stays as it was. What no edit is about stays in it: styles, pictures, charts, headers, comments.

- **All edits or none.** If a text is not found, or is there more than once, the model gets an error that says so, and no file is made.
- **Rows:** when rows are added or deleted, formulas in all sheets, charts, tables, filters, conditional formats and names follow. A sum over rows also takes in the new ones right below its last row.
- **Results of formulas** are removed, because they can be wrong after a change. See [Good to know](#good-to-know). Pivot tables keep the old numbers until you refresh them.
- **What was deleted is gone,** also pictures and texts that Office files keep in other places. A pivot table can still have the old data.
- **Refused:** files with macros, a digital signature or a password, templates, and workbooks in the strict format. So are changes that would lose something, such as a new text for a paragraph with a picture, a link or a comment, deleted rows with comments, or new rows in a sheet with a pivot table or buttons.
- **Not possible:** new pictures, other fonts, colors or page layouts, tracked changes, and charts in a sheet that is there. Text in headers, footers and notes only changes when a text is replaced everywhere.
- The numbers of a chart on a slide are replaced together with its small workbook, so other things in that one are lost.

- **For another month:** the timesheet for the next month, or a similar new version of a file, is a changed copy with a new name. Formats, widths and formulas stay, and the hours of the old month are emptied.

## Number formats

The model sees the formats of each sheet together with its text, such as `C2:C32 [hh]:mm`. Values that it writes get the format of their cell, row or column, so `8:30` in such a cell is a time with which formulas can calculate. New sheets have formats for times of a day and for durations, and can take over those of an attached file.

Files that were attached with version 0.12.1 or older have a text without formats. Attach them again.

## Preview

**Preview** beside a file shows it in the chat. That works for `.docx`, `.xlsx` and `.pptx`, also from other MCP servers. The browser draws the file, so it can look different from Office:

- **Fonts** that the computer does not have are replaced by similar ones, so lines and pages can break elsewhere.
- **Results of formulas** are often not in the file. The preview calculates `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `COUNTA`, `ROUND`, `ABS`, `IF`, `IFERROR`, `AND`, `OR`, `NOT`, `SUMIF`, `COUNTIF`, and what consists of numbers and cells. With other functions, the cell shows the formula and not its result.
- **Charts in workbooks** are not shown. Those on slides are.
- Sheets are shown up to row 1,000 and column 100, and files up to 20 MB.

The preview runs in a frame, see [Security](security.md#models-and-tools). If a reverse proxy adds `X-Frame-Options: DENY`, no preview appears. `SAMEORIGIN` is fine.

## Setup

The [Compose file](deployment.md) of llama-chat starts it already. On its own:

```sh
docker build -t chat-docs services/chat-docs
docker run -d --name chat-docs --read-only -e CHAT_DOCS_KEY=… -p 127.0.0.1:8090:8090 chat-docs
```

Then add it to the config of llama-chat, with the same key, for example from `openssl rand -hex 32`:

```yaml
mcp_servers:
  docs:
    url: http://127.0.0.1:8090/mcp
    headers:
      Authorization: Bearer ${MCP_DOCS_KEY}
```

Keep the name `docs`, which the built-in skills expect.

| Variable | Default | Meaning |
|---|---|---|
| `CHAT_DOCS_KEY` | required | The key that llama-chat sends |
| `CHAT_DOCS_LISTEN` | `0.0.0.0:8090` | Address and port |
| `CHAT_DOCS_TEMPLATES` | none | Folder with own [templates](#templates) |

`GET /healthz` answers `ok` without the key.

## Good to know

- **Formulas have no stored results.** Excel and LibreOffice calculate them when the file opens. In the protected view of Excel, and in previews on phones or in mail, these cells are empty until editing is allowed. The [preview](#preview) in the chat calculates the usual ones.
- **The numbers come from the model.** The server checks the form and not whether they are right. Small models make mistakes in large tables.
- **Files of users are not trusted.** Each one is read or changed in a process of its own, with limits.
- **Nothing is stored,** and the server opens no connections. Formulas that load data from elsewhere or refer to other files are refused.

## Templates

Without templates, the files have a neutral look. For your own, put one or both of these files into a folder, mount it, and set `CHAT_DOCS_TEMPLATES` to it. Restart the server after changes.

- **`document.docx`**: styles, page size, headers and footers stay, and the content is removed. It needs the styles Title, Subtitle, Heading 1 to 3, List Bullet, List Bullet 2, List Number and List Number 2. Word only saves the ones that were used, so use each once.
- **`deck.pptx`**: the master and its layouts stay, and the slides are removed. It needs a layout with a title and a subtitle, one with a title and one content, and one with a title and two contents. Their names and language do not matter. The first of each kind is used.

If something is missing, the server does not start and says what. Whether text fits on a slide is estimated for the neutral look, so look at some slides if yours has larger letters.

There is no template for workbooks.

## Limits

| What | Limit |
|---|---|
| Request | 30 MiB |
| Reading or changing a file | 30 seconds, 700 MiB of memory, 300 MiB unpacked, 2 million characters |
| Looking at a file | 40,000 characters at once |
| Changes | 200 edits at once, in files up to 20 MB |
| Workbook | 20 sheets, 50,000 cells |
| Document | 1,000 blocks, 10,000 cells in tables |
| Deck | 100 slides, each with about 12 lines of text |

Files are made and read one at a time. The largest take a few seconds.

llama-chat calls the tool `read_attachment` when a user attaches a file. Models do not see it.

The tools that change or show a file take it as `file`, with its `name` and the `content` in base64. Models do not see that either: they give the number of a file in the conversation, and llama-chat puts in the file. That needs the name `docs` for the server.

Wrong input is refused before a file is made, with a list of what to correct, so the model can try again.

## Why Python

The rest of llama-chat is Rust. In a [trial](https://github.com/vildibald/llama-chat/issues/3) in December 2026, both languages made the same files:

| Format | Python | Rust | Better |
|---|---|---|---|
| xlsx | XlsxWriter 3.3 | rust_xlsxwriter 0.107 | Equal |
| docx | python-docx 1.2 | docx-rs 0.4: no templates, every style by hand | Python |
| pptx | python-pptx 1.0 | deckwright 0.1: needs a template from elsewhere. ppt-rs 0.2: LibreOffice cannot open its charts | Python |

A second runtime for workbooks alone is not worth it, so Python makes all three. The chat only sees MCP tools and does not depend on this choice.
