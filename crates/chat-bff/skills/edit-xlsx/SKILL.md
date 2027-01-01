---
name: edit-xlsx
description: Changes an Excel workbook (.xlsx) that is there already, attached by the user or made in this conversation. Use it to set cells and formulas, to add or delete rows, and to add, rename or delete sheets. Everything else stays, also its look, charts and pictures. Not for a new workbook.
metadata:
  llama-chat-tools: docs__edit_xlsx
---

# Changing Excel workbooks

Change the file with the tool `docs__edit_xlsx`. Never make the workbook anew for a change.

## Which file

`file` is the number from the notes in the conversation, such as `[The user has attached file 1: …]` or `["Sales.xlsx" is file 2.]`. Each change makes a new file with a number of its own. Go on with the newest one, or earlier changes are missing.

## Which edit

- Values and formulas: `set_cells`. The text of a file has the letters of the columns and the numbers of the rows. In a workbook that you have made yourself, the header is row 1.
- A new column: `set_cells` in the first free column, with the header and one formula for each row. `like` gives a cell the look and the number format of another one, such as that of the prices.
- New rows: `add_rows`. `after_row` is the row above them. To add data above a row with sums, take the last row with data, and the sums grow with it. Give one value for each column from A on, also the formulas that the rows above have.
- Rows away: `delete_rows`. Sheets: `add_sheet`, `rename_sheet`, `delete_sheet`.

All rows, cells and names of sheets are those of the file as it is now, also after an edit that moves rows. Formulas that refer to moved cells follow them. In a new row, `{row}` is its own number: `"=B{row}*C{row}"`. In the next call, count again.

Put all edits into one call. If one fails, none was done: correct it and send all of them again.

## Formulas

- Whatever follows from other cells is a formula.
- Use English names, commas between arguments and a dot in numbers: `=IF(B2>10,B2*0.9,B2)`.
- Functions with more than one result, such as `FILTER` and `SORT`, and those that load data from elsewhere do not work here.

## Care

- Change only what the user wants, and use their numbers exactly. Mention other mistakes instead of correcting them.
- If the tool says `#REF!`, other formulas used what you have deleted. Tell the user, or correct them.
- The tool cannot make or change charts in a sheet that is there, colors, widths or filters. If the user wants that, say so.

## Afterwards

The user already sees the new file below your call. Say in one or two sentences what has changed. Do not repeat the table and do not write a link.
