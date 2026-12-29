import assert from "node:assert/strict";
import { test } from "node:test";

import {
  Calculator,
  CellError,
  type Grid,
  type Source,
  type Value,
} from "../src/preview/formulas.ts";

type Input = Value | CellError | Source;

/** Texts that begin with = are formulas. */
function grid(name: string, rows: Input[][]): Grid {
  const source = (input: Input | undefined): Source | undefined => {
    if (input === undefined || input === null) {
      return undefined;
    }
    if (typeof input === "string" && input.startsWith("=")) {
      return { value: null, formula: input.slice(1) };
    }
    return typeof input === "object" && "value" in input
      ? input
      : { value: input };
  };
  return {
    name,
    rows: rows.length,
    columns: Math.max(...rows.map((row) => row.length)),
    cell: (row, column) => source(rows[row]?.[column]),
  };
}

const data = grid("Data", [
  ["Item", "Pieces", "Price"],
  ["Tea", 2, 1.5],
  ["Coffee", 10, 0.5],
  ["tea", 3, null],
  ["7", true, new CellError("#N/A")],
]);
const other = grid("Year 2026's", [[100, 200]]);

function result(formula: string): Value | string | undefined {
  const sheet = grid("Sheet", [[`=${formula}`]]);
  const value = new Calculator([sheet, data, other]).value(0, 0, 0);
  return value instanceof CellError ? value.code : value;
}

function check(cases: Record<string, Value | undefined>): void {
  for (const [formula, expected] of Object.entries(cases)) {
    assert.equal(result(formula), expected, formula);
  }
}

test("calculates in the order of Excel", () => {
  check({
    "1+2*3": 7,
    "(1+2)*3": 9,
    "-2^2": 4,
    "2^3^2": 64,
    "2^-1": 0.5,
    "10-4-3": 3,
    "50%*8": 4,
    "1.5e2 / 3": 50,
    '"a"&1+1&TRUE': "a2TRUE",
    '"say ""hi"""': 'say "hi"',
    '"3"+1': 4,
    "1/0": "#DIV/0!",
    '"a"+1': "#VALUE!",
    "(-8)^0.5": "#NUM!",
    "0^0": "#NUM!",
  });
});

test("compares like Excel", () => {
  check({
    "0.1+0.2=0.3": true,
    '"Tea"="TEA"': true,
    '"é"="e"': false,
    '2<"1"': true,
    "1<>1": false,
    "3>=3": true,
    'Data!Z9=""': true,
    "Data!Z9=0": true,
  });
});

test("reads cells of all sheets", () => {
  check({
    "Data!B2*Data!$C$2": 3,
    "'Year 2026''s'!B1": 200,
    "SUM('Year 2026''s'!A1:B1)": 300,
    "data!A2": "Tea",
    "Data!Z9": 0,
    "Data!C5": "#N/A",
    "Gone!A1": undefined,
  });
});

test("knows the common functions", () => {
  check({
    "SUM(Data!B2:B4)": 15,
    "sum(Data!B:B, 1, Data!B2)": 18,
    "SUM(Data!B4:B2)": 15,
    "SUM(Data!C2:C5)": "#N/A",
    "AVERAGE(Data!B2:B4)": 5,
    "AVERAGE(Data!A1:A3)": "#DIV/0!",
    "MIN(Data!B:B)": 2,
    "MAX(Data!B:B, 11)": 11,
    "MAX(Data!A1:A3)": 0,
    "COUNT(Data!A1:C5)": 5,
    "COUNTA(Data!C1:C5)": 4,
    "ABS(-3)": 3,
    "ROUND(1.005, 2)": 1.01,
    "ROUND(-2.5, 0)": -3,
    "ROUND(1234.5, -2)": 1200,
    "ROUND(0.00000001, 2)": 0,
    'IF(1>2, 1/0, "no")': "no",
    "IF(1>2, 1)": false,
    "IF(TRUE,,1)": 0,
    "IFERROR(1/0, 5)": 5,
    "IFERROR(Data!B2, 5)": 2,
    "AND(1<2, TRUE)": true,
    "OR(1>2, FALSE)": false,
    "NOT(0)": true,
    'SUMIF(Data!A2:A4, "tea", Data!B2:B4)': 5,
    'SUMIF(Data!A:A, "T*", Data!B:B)': 5,
    'SUMIF(Data!B2:B4, ">2")': 13,
    'COUNTIF(Data!B2:B4, "<>3")': 2,
    "COUNTIF(Data!B2:B4, 10)": 1,
    "COUNTIF(Data!A2:A3, Data!A2)": 1,
  });
});

test("does not guess", () => {
  for (const formula of [
    "VLOOKUP(1, Data!A1:B4, 2)",
    "SUM(1",
    "1 2",
    "Data!A1 Data!B1",
    "Data!A1:A3",
    "Data!A1:A3*2",
    "prices",
    "{1,2}",
    "Table[Price]",
    '"5%"+1',
    '"2026-01-01"+1',
    'COUNTIF(Data!A1:A5, ">2026-01-01")',
    'COUNTIF(Data!A2:A5, "=")',
    // Excel would count the text 7 as well.
    "COUNTIF(Data!A2:A5, 7)",
    "SUM()",
    "",
  ]) {
    assert.equal(result(formula), undefined, formula);
  }
});

test("formulas use other formulas", () => {
  const rows: Input[][] = [
    [1, "=A1*2", "=B1+A2"],
    ["=C2", "=A2", "=B2+1"],
    ["=TODAY()", "=A3+1", "=IFERROR(A3, 0)"],
  ];
  const calculator = new Calculator([grid("Sheet", rows)]);
  assert.equal(calculator.value(0, 0, 1), 2);
  // A circle, and what depends on it or on something unknown.
  for (const [row, column] of [
    [0, 2],
    [1, 0],
    [1, 1],
    [1, 2],
    [2, 1],
    [2, 2],
  ] as const) {
    assert.equal(calculator.value(0, row, column), undefined);
  }
});

test("believes stored results, but not 0", () => {
  const rows: Input[][] = [
    [
      { value: 5, formula: "TODAY()" },
      { value: 0, formula: "1+1" },
      { value: 0, formula: "TODAY()" },
      { value: null, formula: "1+1", isPlain: false },
      "=A1+B1",
    ],
  ];
  const calculator = new Calculator([grid("Sheet", rows)]);
  const values = [0, 1, 2, 3, 4].map((x) => calculator.value(0, 0, x));
  assert.deepEqual(values, [5, 2, undefined, undefined, 7]);
});

test("long columns do not block the page", () => {
  const rows: Input[][] = Array.from({ length: 20_000 }, (_, row) => [
    row === 0 ? 1 : `=A${row}+1`,
    "=SUM(A:A)",
  ]);
  const calculator = new Calculator([grid("Sheet", rows)]);
  const start = performance.now();
  // From the end, all of them depend on each other.
  calculator.value(0, 19_999, 0);
  assert.equal(calculator.value(0, 500, 0), 501);
  for (let row = 0; row < 1000; row += 1) {
    calculator.value(0, row, 1);
  }
  assert.ok(performance.now() - start < 5000);
});
