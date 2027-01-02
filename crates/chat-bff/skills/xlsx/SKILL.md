---
name: xlsx
description: Makes new Excel workbooks (.xlsx) with formulas, sums and charts. Use it whenever the user wants an Excel file or a spreadsheet. Not for a table in the chat. Not for questions about an attached file, whose text you have already. To change a file that is there already, or to make a new version of it, such as the timesheet for the next month, use edit-xlsx if there is such a skill.
metadata:
  llama-chat-tools: docs__create_xlsx
---

# Excel workbooks

Make the workbook with the tool `docs__create_xlsx`. Do not write the table into the chat first.

## Before you make it

- Use the numbers of the user exactly. Never invent data. If data is missing, ask, or use clear examples and say so.
- If the request is clear enough, make the file right away instead of asking about details.

## Structure

- One table for each sheet, with one kind of thing in each row. Put another kind of thing into a sheet of its own.
- Short headers that say what a column has. A unit belongs into the header or into the format, not into the cells.
- Choose the format of each column: `currency` for money, `percent` for shares (0.05 is 5 %), `integer` for pieces, `date` for days (YYYY-MM-DD), `duration` for hours worked and their sums (`"8:30"`), `time` for times of a day (`"8:30"`). Use `text` for phone numbers, codes and years.

- Set `number_format` only if the user wants another look, or to take over that of an attached file. The line `Formats` at the beginning of each of its sheets has it, such as `[hh]:mm` or `dd.mm.yyyy`.

## Formulas

- Whatever follows from other cells is a formula, so that it stays right when the user changes a number.
- The header is row 1, so the first of your rows is row 2: the formula in your third row refers to row 4.
- A column with formulas never has the format `text`. Use `number`, also if the results are texts: `=IF(C2>B2,"Yes","No")`.
- Use English names, commas between arguments and a dot in numbers: `=IF(B2>10,B2*0.9,B2)`.
- Do not write a row with sums yourself. Name the columns in `totals`.
- To refer to another sheet: `=Prices!B2`, or `='Unit prices'!B2` if its name has spaces.

## Charts

Add a chart only if it helps or the user wants one: `column` to compare, `line` for a development over time, `pie` for parts of a whole with at most six parts.

## Changes

To change a file that is there already, or to make one like it for another month, load the skill `edit-xlsx` and use its tool, which keeps the rest of the file.

Only if there is no such skill, make a new file: send the whole workbook again, with all sheets and rows, and change only what the user wants. Never shorten the rest. Of a file that the user has attached, you only have the text, so say that its own look, pictures and charts are not in the new file. Keep its formulas and, with `number_format`, its formats.

## Afterwards

The user already sees the file below your call. Say in one or two sentences what is in it, and what you assumed. Do not repeat the table and do not write a link.
