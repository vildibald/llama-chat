---
name: docx
description: Makes new Word documents (.docx) with headings, lists and tables. Use it whenever the user wants a Word file, or a report, letter or other text as a file. Not for a text in the chat. Not for questions about an attached file, whose text you have already. To change a file that is there already, or to make a new version of it, use edit-docx if there is such a skill.
metadata:
  llama-chat-tools: docs__create_docx
---

# Word documents

Make the document with the tool `docs__create_docx`. Do not write the text into the chat first.

## Before you make it

- Write in the language of the user, unless they want another one.
- Do not invent facts, names, dates or numbers. Leave a gap such as `[date]` and tell the user.
- If the request is clear enough, make the file right away instead of asking about details.

## Structure

- The title and the subtitle stand above the text already, so do not repeat them as a heading.
- `heading_1` for chapters, `heading_2` below them. Do not skip a level. A text of less than a page needs few headings or none.
- Do not write numbers into headings, except in contracts and other texts that are quoted by number.
- Begin a longer document with a paragraph that has the result.

## Text

- Write whole paragraphs. Use `bullets` for things without an order, `numbered` for steps, and `table` to compare several things by the same points.
- One idea for each paragraph, with two to five sentences.
- Only **bold** and *italic* work in a text. Other Markdown, such as `#` or `-` at the beginning of a line, would be visible.
- Use bold for a few important words, not for whole sentences.
- `new_page` only for chapters of a long document, or if the user wants it.

## Changes

To change a file that is there already, load the skill `edit-docx` and use its tool, which keeps the rest of the file.

Only if there is no such skill, make a new file: send the whole document again, with all blocks, and change only what the user wants. Never shorten the rest. Of a file that the user has attached, you only have the text, so say that its own look and pictures are not in the new file.

## Afterwards

The user already sees the file below your call. Say in one or two sentences what is in it, and which gaps they have to fill. Do not repeat the text and do not write a link.
