---
name: edit-xlsx
description: Changes an Excel workbook (.xlsx) that is there already, attached by the user or made in this conversation, also to make a new version of it, such as the timesheet for the next month. Use it to set cells and formulas, to add or delete rows, and to add, rename or delete sheets. Everything else stays, also its look, charts and pictures. Not for a new workbook.
metadata:
  llama-chat-tools: docs__edit_xlsx docs__read_xlsx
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

## Formats

A cell has a number format, which the user chose on purpose. Keep it, also if nobody mentions it.

- Before you write, look at the line `Formats` at the beginning of each sheet, such as `C2:C32 [hh]:mm`. If it is missing or ends with "more", call `docs__read_xlsx`.
- A cell keeps its format when it gets a new value, and new rows get that of the row above. Outside of these areas, name a cell with the right format in `like`.
- Write what fits to the format: `"8:30"` for hours and times such as `[hh]:mm`, and not 8.5 or "8 h". `"2026-06-01"` for dates, whatever they look like. 0.05 for 5 %.
- Results have a format, too: a sum of hours needs `[hh]:mm`, or it begins again after 24 hours.

## The same file for another month

For a new version of a file, such as the timesheet for the next month, change the old one. All formats, widths, colors and formulas then stay, and the old file is not touched.

- Set `new_name`, and `rename_sheet` if the name of the sheet has the old month. Look for the month in titles, too.
- Set the new dates and weekdays. If the month has more or fewer days, use `add_rows` or `delete_rows`, and check that sums still have all rows.
- If weekends look different, give each day the look of a fitting one with `like`.
- Empty what was only true for the old month with null, such as the hours worked. Do not invent new ones. Formulas and what is the same each month stay.
- Say what you have emptied and what the user has to fill in.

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
