---
name: edit-pptx
description: Changes a PowerPoint presentation (.pptx) that is there already, attached by the user or made in this conversation, also to make a new version of it, such as the same slides for another quarter. Use it to correct texts, tables, charts and notes, and to add, move or delete slides. Everything else stays, also its look and pictures. Not for a new presentation.
metadata:
  llama-chat-tools: docs__edit_pptx docs__read_pptx
---

# Changing PowerPoint presentations

Change the file with the tool `docs__edit_pptx`. Never make the presentation anew for a change.

## Which file

`file` is the number from the notes in the conversation, such as `[The user has attached file 1: …]` or `["Plan.pptx" is file 2.]`. Each change makes a new file with a number of its own. Go on with the newest one, or earlier changes are missing.

## Which edit

- A few words: `replace_text`. Copy `find` exactly, from one line. `only_slide` is null for a name or a date in the whole deck, also in the notes.
- All items of a text box: `set_items`. `old_text` is its first line. Send all items, also those that stay.
- What the speaker says: `set_notes`, always with all notes of the slide.
- Tables: `set_table_row`, `add_table_rows`, `delete_table_row`. A row is its cells with ` | ` between them, as you have read it.
- The numbers of a chart: `set_chart`, with all categories and series. It keeps its kind and its look.
- Slides: `add_slide`, `move_slide`, `delete_slide`.

All numbers of slides are those of the file as it is now, also after an edit that adds, moves or deletes slides. In the next call, count again.

Put all edits into one call. If one fails, none was done: correct it and send all of them again.

## A new version

For a new version of the whole presentation, such as the same slides for another quarter, change the old one and set `new_name`. Look for every name, date and number of the old version, also in notes and charts. `docs__read_pptx` shows the layouts and the place of each text, if you need them.

## Care

- Change only what the user wants. Mention other mistakes instead of correcting them.
- New text needs about as much room as the old one. 3 to 5 items with at most 12 words fit on a slide. The tool does not check it.
- The tool cannot change pictures, colors, animations or the design. If the user wants that, say so.

## Afterwards

The user already sees the new file below your call. Say in one or two sentences what has changed. Do not repeat the slides and do not write a link.
