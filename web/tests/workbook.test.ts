import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";

import { readXlsx, writeXlsx, type Workbook } from "hucre";

import { addFallbacks, replaceBullets } from "../src/preview/fonts.ts";
import {
  MAX_ROWS,
  colorOf,
  columnName,
  toViews,
  type SheetView,
} from "../src/preview/workbook.ts";

const read = (bytes: Uint8Array): Promise<Workbook> =>
  readXlsx(bytes, { readStyles: true, dates: "serial" });
const texts = (view: SheetView | undefined, row: number) =>
  // Intl puts characters between digits that look like spaces.
  view?.rows[row]?.cells.map((cell) => cell?.text.replace(/\s/g, " "));

test("shows a workbook of chat-docs with its sums", async () => {
  const path = "../services/chat-docs/samples/sample.xlsx";
  const views = toViews(await read(await readFile(path)), "en");
  assert.deepEqual(
    views.map(({ name }) => name),
    ["Predaj", "Štvrťroky"],
  );
  const [sales, quarters] = views;
  assert.equal(sales?.rows[0]?.cells[0]?.text, "Dátum");
  assert.match(sales.rows[0].cells[0].style, /bold.*#ffffff.*#1f4e79/);
  assert.equal(texts(sales, 1)?.[0], "2026-01-15");
  assert.equal(texts(sales, 1)?.[4], "5.0%");
  assert.equal(texts(sales, 1)?.[5], "1,698.60 €");
  // The sums have no color of their own.
  assert.match(sales.rows[5]?.cells[2]?.style ?? "", /;color:#000000;/);
  assert.deepEqual(sales.notes, []);
  assert.equal(texts(quarters, 1)?.[3], "14.3%");
  assert.deepEqual(quarters?.notes, ["Charts are only in the file."]);
});

test("shows what is unusual", async () => {
  const bytes = await writeXlsx({
    sheets: [
      {
        name: "Merged",
        rows: [
          ["Title", null, 1234.5],
          [true, 0.1 + 0.2, "text"],
        ],
        merges: [{ startRow: 0, startCol: 0, endRow: 0, endCol: 1 }],
      },
      { name: "Secret", rows: [[1]], hidden: true },
      {
        name: "Long",
        rows: Array.from({ length: MAX_ROWS + 5 }, (_, row) => [row + 1]),
      },
    ],
  });
  const [merged, long, ...more] = toViews(await read(bytes), "sk");
  assert.equal(more.length, 0);
  assert.equal(merged?.rows[0]?.cells[0]?.columns, 2);
  assert.equal(merged.rows[0].cells[1], null);
  assert.deepEqual(texts(merged, 0), ["Title", undefined, "1234,5"]);
  assert.deepEqual(texts(merged, 1), ["TRUE", "0,3", "text"]);
  assert.equal(long?.rows.length, MAX_ROWS);
  assert.match(long.notes.join(), /1005 rows/);
});

test("says when only Excel knows a result", async () => {
  const cells = new Map([
    ["0,1", { value: null, formula: "TODAY()" }],
    ["0,2", { value: null, formula: "SUM(A1:A1)" }],
    ["0,3", { value: null, formula: "A1/0" }],
  ]);
  const bytes = await writeXlsx({
    sheets: [{ name: "Sheet", rows: [[3]], cells }],
  });
  const [view] = toViews(await read(bytes), "en");
  assert.deepEqual(texts(view, 0), ["3", "=TODAY()", "3", "#DIV/0!"]);
  assert.equal(view?.rows[0]?.cells[1]?.isFormula, true);
  assert.match(view.notes.join(), /Excel calculates/);
});

test("names columns and colors", () => {
  assert.deepEqual([0, 25, 26, 701, 702].map(columnName), [
    "A",
    "Z",
    "AA",
    "ZZ",
    "AAA",
  ]);
  assert.equal(colorOf({ rgb: "FF1F4E79" }), "#1f4e79");
  const theme = ["0000FE", "FFFFFF", "333333", "EEEEEE", "4F81BD"];
  assert.equal(colorOf({ theme: 1, tint: 0.5 }, theme), "#8080ff");
  assert.equal(colorOf({ theme: 0 }, theme), "#ffffff");
  assert.equal(colorOf({ theme: 4 }, theme), "#4f81bd");
  assert.equal(colorOf({ rgb: "red;}" }), null);
  assert.equal(colorOf({ indexed: 64 }), null);
});

test("documents have fonts and bullets everywhere", () => {
  assert.equal(
    addFallbacks("--docx-minorHAnsi-font: Cambria;\n font-family: Arial;"),
    '--docx-minorHAnsi-font: Cambria, "Caladea", serif;\n font-family: Arial, "Liberation Sans", sans-serif;',
  );
  const variable = "font-family: var(--docx-minorHAnsi-font);";
  assert.equal(addFallbacks(variable), variable);
  assert.match(addFallbacks("font-family: 'My Sans Serif'}"), /, sans-serif}$/);
  assert.equal(replaceBullets('"\uf0b7\\9" "\uf0a7"'), '"•\\9" "▪"');
});
