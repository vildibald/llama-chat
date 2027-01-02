---
name: pptx
description: Makes new PowerPoint presentations (.pptx) with bullets, columns, tables, charts and notes. Use it whenever the user wants a presentation or slides. Not for questions about an attached file, whose text you have already. To change a file that is there already, or to make a new version of it, use edit-pptx if there is such a skill.
metadata:
  llama-chat-tools: docs__create_pptx
---

# PowerPoint presentations

Make the presentation with the tool `docs__create_pptx`. Do not write the slides into the chat first.

## Before you make it

- Write in the language of the user, unless they want another one.
- Do not invent numbers for charts. If the user gave none, use other slides, or say clearly that the numbers are examples.
- Without a wish for the length: about one slide for each minute of the talk, or 6 to 10 slides.

## Structure

- The first slide has the type `title`. The last one has the conclusion or the next steps, not only "Thank you".
- One idea for each slide. Its title says the idea: "Sales grew by a third" is better than "Sales".
- Vary the slides: `columns` to compare two things, `table` for facts by the same points, `chart` for numbers, and `bullets` for the rest.

## Text on slides

- 3 to 5 bullets, each with at most 12 words. No whole sentences and no dot at the end.
- About 12 lines fit on a slide, and in `columns` a line has only about 34 characters. If the tool says that it is too much, split the slide instead of leaving something out.
- A table has at most 6 columns and 10 rows with short texts.
- What the speaker says belongs into `notes`, if the user wants to give a talk.

## Charts

`column` to compare, `line` for a development over time, `pie` for parts of a whole with one series and at most six parts. Say the unit in the title of the slide or in the name of the series.

## Changes

To change a file that is there already, load the skill `edit-pptx` and use its tool, which keeps the rest of the file.

Only if there is no such skill, make a new file: send the whole presentation again, with all slides and notes, and change only what the user wants. Never shorten the rest. Of a file that the user has attached, you only have the text, so say that its own look, pictures and charts are not in the new file.

## Afterwards

The user already sees the file below your call. Say in one or two sentences what is in it. Do not repeat the slides and do not write a link.
