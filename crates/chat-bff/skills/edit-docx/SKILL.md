---
name: edit-docx
description: Changes a Word document (.docx) that is there already, attached by the user or made in this conversation, also to make a new version of it, such as the same letter for someone else. Use it for every correction, addition or removal in such a file. Everything else in it stays, also its look and pictures. Not for a new document.
metadata:
  llama-chat-tools: docs__edit_docx docs__read_docx
---

# Changing Word documents

Change the file with the tool `docs__edit_docx`. Never make the document anew for a change.

## Which file

`file` is the number from the notes in the conversation, such as `[The user has attached file 1: …]` or `["Report.docx" is file 2.]`. Each change makes a new file with a number of its own. Go on with the newest one, or earlier changes are missing.

## Which edit

- A few words: `replace_text`. Copy `find` exactly, from one paragraph. For a name or a date in the whole document, set `everywhere` to true, which also reaches headers and footers.
- A whole paragraph, heading or item: `rewrite_paragraph`.
- Something new: `insert_blocks`, with the same blocks as in a new document.
- Something away: `delete_blocks`, from one paragraph to another.
- Tables: `set_table_row`, `add_table_rows`, `delete_table_row`. A row is its cells with ` | ` between them, as you have read it.

Put all edits into one call. They run in their order, so a later one finds the text as the earlier ones left it. If one fails, none was done: correct it and send all of them again.

## A new version

For a new version of the whole document, such as the same letter for someone else, change the old one and set `new_name`. Look for every name, date and number of the old version, also in headers and footers. `docs__read_docx` shows headers, footers, comments and the style of each paragraph, if you need them.

## Care

- Change only what the user wants. Mention other mistakes instead of correcting them.
- Write in the language and the style of the document.
- A note such as "characters. Here are the first" means that you have not read everything. Read on before you change the rest.
- Headers, footers, comments and text in pictures are not in the text that you have. `docs__read_docx` shows all of them except pictures.
- The tool cannot change pictures, page layout, fonts or colors, and does not mark changes. If the user wants that, say so.

## Afterwards

The user already sees the new file below your call. Say in one or two sentences what has changed. Do not repeat the text and do not write a link.
