import { formatValue } from "hucre";
import type { Cell, Sheet, Workbook } from "hucre";

import { Calculator, CellError, type Grid, type Value } from "./formulas.ts";

/** More would make the page slow. */
export const MAX_ROWS = 1000;
export const MAX_COLUMNS = 100;

export interface CellView {
  text: string;
  /** Only Excel knows the result. */
  isFormula: boolean;
  style: string;
  rows: number;
  columns: number;
}

export interface RowView {
  number: number;
  /** Null where another cell goes on. */
  cells: (CellView | null)[];
}

export interface SheetView {
  name: string;
  columns: { name: string; width: number }[];
  rows: RowView[];
  /** What is missing, for the user. */
  notes: string[];
}

/** 0 is A, 26 is AA. */
export function columnName(index: number): string {
  const rest = index >= 26 ? columnName(Math.floor(index / 26) - 1) : "";
  return rest + String.fromCharCode(65 + (index % 26));
}

/** `workbook` has to be read with styles, and with dates as numbers. */
export function toViews(workbook: Workbook, locale: string): SheetView[] {
  const { sheets } = workbook;
  const calculator = new Calculator(sheets.map(toGrid));
  const views: SheetView[] = [];
  sheets.forEach((sheet, index) => {
    const isGrid = sheet.kind === undefined || sheet.kind === "worksheet";
    if (isGrid && !sheet.hidden && !sheet.veryHidden) {
      views.push(toView(workbook, sheet, index, calculator, locale));
    }
  });
  return views;
}

function toGrid(sheet: Sheet): Grid {
  return {
    name: sheet.name,
    rows: sheet.rows.length,
    columns: width(sheet),
    cell(row, column) {
      const cell = sheet.cells?.get(`${row},${column}`);
      if (!cell) {
        const value = sheet.rows[row]?.[column];
        return value === undefined ? undefined : { value: plain(value) };
      }
      if (cell.type === "error" && cell.formula === undefined) {
        return { value: new CellError(String(cell.value)) };
      }
      const { formula, formulaResult = null } = cell;
      if (formula === undefined) {
        return { value: plain(cell.value) };
      }
      const value = plain(formulaResult);
      return {
        value:
          cell.formulaResultType === "error" && value !== null
            ? new CellError(String(value))
            : value,
        formula,
        isPlain: cell.formulaType === undefined,
      };
    },
  };
}

/** Dates are read as numbers, so there are none. */
const plain = (value: Cell["value"]): Value =>
  value instanceof Date ? null : value;

const width = (sheet: Sheet): number =>
  sheet.rows.reduce((most, row) => Math.max(most, row.length), 0);

function toView(
  workbook: Workbook,
  sheet: Sheet,
  index: number,
  calculator: Calculator,
  locale: string,
): SheetView {
  const [allRows, allColumns] = [sheet.rows.length, width(sheet)];
  const shownRows = Math.min(allRows, MAX_ROWS);
  const columns = Array.from(
    { length: Math.min(allColumns, MAX_COLUMNS) },
    (_, column) => column,
  ).filter((column) => !sheet.columns?.[column]?.hidden);
  const [spans, covered] = merged(sheet, shownRows);
  let hasFormulas = false;

  const rows: RowView[] = [];
  for (let row = 0; row < shownRows; row += 1) {
    if (sheet.rowDefs?.get(row)?.hidden) {
      continue;
    }
    const cells = columns.map((column): CellView | null => {
      const key = `${row},${column}`;
      if (covered.has(key)) {
        return null;
      }
      const cell = sheet.cells?.get(key);
      const value = calculator.value(index, row, column);
      const isFormula = value === undefined;
      hasFormulas ||= isFormula;
      return {
        text: isFormula
          ? `=${cell?.formula ?? ""}`
          : show(value, cell, workbook, locale),
        isFormula,
        style: styleOf(cell, value, workbook),
        ...(spans.get(key) ?? { rows: 1, columns: 1 }),
      };
    });
    rows.push({ number: row + 1, cells });
  }

  const notes: string[] = [];
  if (allRows > shownRows || allColumns > MAX_COLUMNS) {
    notes.push(
      `Only a part of the sheet is shown: it has ${allRows} rows and ${allColumns} columns.`,
    );
  }
  if (sheet.charts?.length) {
    notes.push("Charts are only in the file.");
  }
  if (hasFormulas) {
    notes.push("Excel calculates the cells that show a formula here.");
  }
  return {
    name: sheet.name,
    columns: columns.map((column) => ({
      name: columnName(column),
      // The width counts digits of the usual font.
      width: Math.round(
        (sheet.columns?.[column]?.width ?? sheet.defaultColWidth ?? 9) * 7 + 5,
      ),
    })),
    rows,
    notes,
  };
}

/** The size of merged cells, and the cells below them. */
function merged(
  sheet: Sheet,
  shownRows: number,
): [Map<string, { rows: number; columns: number }>, Set<string>] {
  const spans = new Map<string, { rows: number; columns: number }>();
  const covered = new Set<string>();
  const isHidden = (row: number, column: number): boolean =>
    Boolean(sheet.rowDefs?.get(row)?.hidden || sheet.columns?.[column]?.hidden);
  for (const merge of sheet.merges ?? []) {
    const bottom = Math.min(merge.endRow, shownRows - 1);
    const right = Math.min(merge.endCol, MAX_COLUMNS - 1);
    let [rows, columns] = [0, 0];
    for (let row = merge.startRow; row <= bottom; row += 1) {
      rows += sheet.rowDefs?.get(row)?.hidden ? 0 : 1;
      for (let column = merge.startCol; column <= right; column += 1) {
        covered.add(`${row},${column}`);
      }
    }
    for (let column = merge.startCol; column <= right; column += 1) {
      columns += sheet.columns?.[column]?.hidden ? 0 : 1;
    }
    const first = `${merge.startRow},${merge.startCol}`;
    // Otherwise the rest of a merged cell would have no beginning.
    if (rows > 0 && columns > 0 && !isHidden(merge.startRow, merge.startCol)) {
      spans.set(first, { rows, columns });
      covered.delete(first);
    }
  }
  return [spans, covered];
}

function show(
  value: Value | CellError,
  cell: Cell | undefined,
  workbook: Workbook,
  locale: string,
): string {
  if (value === null) {
    return "";
  }
  if (value instanceof CellError) {
    return value.code;
  }
  if (typeof value === "boolean") {
    return value ? "TRUE" : "FALSE";
  }
  if (typeof value === "string") {
    return value;
  }
  // hucre leaves out currencies that are written as [$€] or [$€-41B].
  const format = (cell?.style?.numFmt ?? "General").replace(
    /\[\$([^\]-]*)(?:-[^\]]*)?\]/g,
    (_, symbol: string) => (symbol ? `"${symbol}"` : ""),
  );
  if (format === "General" || format === "@") {
    const digits = { maximumSignificantDigits: 10, useGrouping: false };
    return new Intl.NumberFormat(locale, digits).format(value);
  }
  try {
    const is1904 = workbook.dateSystem === "1904";
    return formatValue(value, format, { locale, is1904 });
  } catch {
    return String(value);
  }
}

type Color = NonNullable<NonNullable<Cell["style"]>["font"]>["color"];

/** As `#rrggbb`. Null for those that depend on the settings of the computer. */
export function colorOf(color: Color, theme: string[] = []): string | null {
  // Excel counts light before dark, but the theme has them the other way round.
  const place = color?.theme ?? -1;
  const known = color?.rgb ?? theme[[1, 0, 3, 2][place] ?? place];
  const [hex] = /[\da-f]{6}$/i.exec(known ?? "") ?? [];
  if (!hex) {
    return null;
  }
  const tint = color?.tint ?? 0;
  const parts = [0, 2, 4].map((at) => {
    const part = parseInt(hex.slice(at, at + 2), 16);
    const tinted = tint < 0 ? part * (1 + tint) : part + (255 - part) * tint;
    return Math.round(tinted).toString(16).padStart(2, "0");
  });
  return `#${parts.join("")}`;
}

function styleOf(
  cell: Cell | undefined,
  value: Value | CellError | undefined,
  workbook: Workbook,
): string {
  const { font, fill, alignment } = cell?.style ?? {};
  const rules: string[] = [];
  const usual =
    typeof value === "number"
      ? "right"
      : typeof value === "boolean" || value instanceof CellError
        ? "center"
        : "left";
  const wanted = alignment?.horizontal ?? "";
  const side = ["left", "center", "right"].includes(wanted) ? wanted : usual;
  rules.push(`text-align:${side}`);
  if (alignment?.vertical === "top") {
    rules.push("vertical-align:top");
  } else if (alignment?.vertical === "center") {
    rules.push("vertical-align:middle");
  }
  if (alignment?.wrapText) {
    rules.push("white-space:pre-wrap");
  }
  if (font?.bold) {
    rules.push("font-weight:bold");
  }
  if (font?.italic) {
    rules.push("font-style:italic");
  }
  if (font?.underline || font?.strikethrough) {
    rules.push(
      `text-decoration:${font.underline ? "underline" : "line-through"}`,
    );
  }
  const ink = colorOf(font?.color, workbook.themeColors);
  if (ink) {
    rules.push(`color:${ink}`);
  }
  if (fill?.type === "pattern" && fill.pattern === "solid") {
    const back = colorOf(fill.fgColor, workbook.themeColors);
    if (back) {
      rules.push(`background:${back}`);
    }
  }
  return rules.join(";");
}
