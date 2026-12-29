/** Calculates the common formulas of a workbook. Whatever is not certain has no result, so that the
 * preview never shows a wrong number. */

export type Value = string | number | boolean | null;

/** What Excel shows in place of a result, such as `#DIV/0!`. */
export class CellError {
  readonly code: string;

  constructor(code: string) {
    this.code = code;
  }
}

/** The result is not known. */
class Unknown extends Error {}

export interface Source {
  value: Value | CellError;
  /** Without `=`. */
  formula?: string | undefined;
  /** Whether the formula can be read on its own. */
  isPlain?: boolean;
}

export interface Grid {
  name: string;
  /** The size of the part in use. */
  rows: number;
  columns: number;
  cell: (row: number, column: number) => Source | undefined;
}

interface Range {
  sheet: number;
  top: number;
  left: number;
  bottom: number;
  right: number;
}

type Operand = Value | Range;
/** A part of a formula. `IF` only calculates what it needs. */
type Part = () => Operand;

const isRange = (operand: Operand): operand is Range =>
  typeof operand === "object" && operand !== null;

/** Many formulas over many cells would block the page. */
const MAX_VISITS = 5_000_000;

const TOKEN = new RegExp(
  [
    /(?<number>(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)/u,
    /"(?<text>(?:[^"]|"")*)"/u,
    /(?:(?:'(?<quoted>(?:[^']|'')+)'|(?<sheet>[\p{L}_][\p{L}\d_.]*))!)?(?<range>\$?[a-z]{1,3}\$?\d+(?::\$?[a-z]{1,3}\$?\d+)?|\$?[a-z]{1,3}:\$?[a-z]{1,3})(?![\p{L}\d_.(!])/u,
    /(?<name>[a-z_][\w.]*)(?=\()/u,
    /(?<truth>true|false)(?![\p{L}\d_.(!])/u,
    /(?<sign><=|>=|<>|[-+*/^&=<>%(),])/u,
  ]
    .map(({ source }) => source)
    .join("|"),
  "iuy",
);

type Token = Record<string, string | undefined>;

function tokens(formula: string): Token[] {
  const found: Token[] = [];
  let at = 0;
  for (;;) {
    while (/\s/.test(formula[at] ?? "")) {
      at += 1;
    }
    if (at === formula.length) {
      return found;
    }
    TOKEN.lastIndex = at;
    const match = TOKEN.exec(formula);
    if (!match?.groups) {
      throw new Unknown();
    }
    found.push(match.groups);
    at = TOKEN.lastIndex;
  }
}

function columnOf(letters: string): number {
  let column = 0;
  for (const letter of letters.toUpperCase()) {
    column = column * 26 + letter.charCodeAt(0) - 64;
  }
  return column - 1;
}

/** Excel compares and shows 15 digits. */
const exact = (value: number): number => Number(value.toPrecision(15));

function finite(value: number): number {
  if (!Number.isFinite(value)) {
    throw new CellError("#NUM!");
  }
  return value;
}

function toNumber(value: Value): number {
  if (typeof value !== "string") {
    return Number(value);
  }
  if (/^\s*[-+]?(?:\d+\.?\d*|\.\d+)\s*$/.test(value)) {
    return Number(value);
  }
  // Excel also reads dates, times and percentages, each as in the country of the user.
  if (/\d/.test(value)) {
    throw new Unknown();
  }
  throw new CellError("#VALUE!");
}

function toText(value: Value): string {
  if (typeof value === "boolean") {
    return value ? "TRUE" : "FALSE";
  }
  const text = typeof value === "number" ? String(exact(value)) : (value ?? "");
  if (typeof value === "number" && text.includes("e")) {
    throw new Unknown();
  }
  return text;
}

function toTruth(value: Value): boolean {
  if (typeof value === "string") {
    throw new CellError("#VALUE!");
  }
  return Boolean(value);
}

/** Below, equal or above 0. Numbers come before texts, and texts before TRUE and FALSE. */
function compare(left: Value, right: Value): number {
  const empty = (other: Value): Value =>
    typeof other === "string" ? "" : typeof other === "boolean" ? false : 0;
  const a = left ?? empty(right);
  const b = right ?? empty(left);
  const order = ["number", "string", "boolean"];
  if (typeof a !== typeof b) {
    return order.indexOf(typeof a) - order.indexOf(typeof b);
  }
  if (typeof a === "string" && typeof b === "string") {
    return a.localeCompare(b, undefined, { sensitivity: "accent" });
  }
  return exact(Number(a)) - exact(Number(b));
}

const COMPARISONS: Record<string, (order: number) => boolean> = {
  "=": (order) => order === 0,
  "<>": (order) => order !== 0,
  "<": (order) => order < 0,
  "<=": (order) => order <= 0,
  ">": (order) => order > 0,
  ">=": (order) => order >= 0,
};

/** Half away from zero, by the digits that a person sees: 1.005 becomes 1.01. */
function round(value: number, digits: number): number {
  const places = Math.trunc(digits);
  const [mantissa = "0", exponent = "0"] = String(exact(Math.abs(value))).split(
    "e",
  );
  const shifted = Number(`${mantissa}e${Number(exponent) + places}`);
  const [back = "0", grown = "0"] = String(Math.round(shifted)).split("e");
  return Math.sign(value) * Number(`${back}e${Number(grown) - places}`);
}

/** What `SUMIF` and `COUNTIF` look for. */
function criterion(wanted: Value): (value: Value | CellError) => boolean {
  if (wanted === null || typeof wanted === "boolean") {
    throw new Unknown();
  }
  const [, sign = "=", rest = ""] =
    /^(<=|>=|<>|[<>=])?([^]*)$/.exec(String(wanted)) ?? [];
  const holds = COMPARISONS[sign];
  if (!holds || rest === "") {
    throw new Unknown();
  }
  if (/^[-+]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i.test(rest)) {
    const number = Number(rest);
    return (value) => {
      if (typeof value === "number") {
        return holds(exact(value) - exact(number));
      }
      // A number that is stored as text.
      if (typeof value === "string" && Number(value || NaN) === number) {
        throw new Unknown();
      }
      return sign === "<>";
    };
  }
  // It may be a date or a percentage, or an order of letters.
  if (/^\W*\d/.test(rest) || !["=", "<>"].includes(sign)) {
    throw new Unknown();
  }
  if (/^(?:true|false)$/i.test(rest) || /[~#]/.test(rest)) {
    throw new Unknown();
  }
  const pattern = rest
    .replace(/[.+^${}()|[\]\\]/g, "\\$&")
    .replaceAll("*", "[^]*")
    .replaceAll("?", "[^]");
  const matches = new RegExp(`^${pattern}$`, "iu");
  return (value) =>
    (typeof value === "string" && matches.test(value)) === (sign === "=");
}

export class Calculator {
  readonly #grids: Grid[];
  readonly #known = new Map<string, Value | CellError | undefined>();
  readonly #busy = new Set<string>();
  #visits = 0;

  constructor(grids: Grid[]) {
    this.#grids = grids;
  }

  /** The value of a cell. Undefined if only Excel knows it. */
  value(
    sheet: number,
    row: number,
    column: number,
  ): Value | CellError | undefined {
    const source = this.#grids[sheet]?.cell(row, column);
    if (!source) {
      return null;
    }
    const { value, formula, isPlain = true } = source;
    // Some programs write 0 as the result of every formula, because they do not calculate.
    if (formula === undefined || (value !== null && value !== 0)) {
      return value;
    }
    const key = `${sheet} ${row} ${column}`;
    if (this.#known.has(key)) {
      return this.#known.get(key);
    }
    if (this.#busy.has(key) || !isPlain) {
      return undefined;
    }
    this.#busy.add(key);
    let result: Value | CellError | undefined;
    try {
      const operand = this.#scalar(new Reader(this, sheet, formula).read());
      // An empty cell counts as 0, and so does -0.
      result =
        typeof operand === "number" ? finite(operand) + 0 : (operand ?? 0);
    } catch (error) {
      if (error instanceof CellError) {
        result = error;
      } else if (!(error instanceof Unknown || error instanceof RangeError)) {
        // A RangeError: the formulas depend on each other over too many cells.
        throw error;
      }
    } finally {
      this.#busy.delete(key);
    }
    this.#known.set(key, result);
    return result;
  }

  sheet(name: string): number {
    const wanted = name.toLowerCase();
    const found = this.#grids.findIndex(
      (grid) => grid.name.toLowerCase() === wanted,
    );
    if (found < 0) {
      throw new Unknown();
    }
    return found;
  }

  range(sheet: number, text: string): Range {
    const [first = "", last = first] = text.replaceAll("$", "").split(":");
    const split = (cell: string) => {
      const [, letters = "", digits] = /^([a-z]+)(\d*)$/i.exec(cell) ?? [];
      return {
        column: columnOf(letters),
        row: digits ? Number(digits) - 1 : -1,
      };
    };
    const [a, b] = [split(first), split(last)];
    const isWhole = a.row < 0;
    const used = this.#grids[sheet]?.rows ?? 0;
    return {
      sheet,
      top: isWhole ? 0 : Math.min(a.row, b.row),
      left: Math.min(a.column, b.column),
      bottom: isWhole ? used - 1 : Math.max(a.row, b.row),
      right: Math.max(a.column, b.column),
    };
  }

  *#cells(range: Range): Generator<Value | CellError> {
    const grid = this.#grids[range.sheet];
    // There is nothing behind the part in use.
    const bottom = Math.min(range.bottom, (grid?.rows ?? 0) - 1);
    const right = Math.min(range.right, (grid?.columns ?? 0) - 1);
    for (let row = range.top; row <= bottom; row += 1) {
      for (let column = range.left; column <= right; column += 1) {
        yield this.#cell(range.sheet, row, column);
      }
    }
  }

  #cell(sheet: number, row: number, column: number): Value | CellError {
    this.#visits += 1;
    const value =
      this.#visits > MAX_VISITS ? undefined : this.value(sheet, row, column);
    if (value === undefined) {
      throw new Unknown();
    }
    return value;
  }

  #scalar(operand: Operand): Value {
    if (!isRange(operand)) {
      return operand;
    }
    const { sheet, top, left, bottom, right } = operand;
    if (top !== bottom || left !== right) {
      throw new Unknown();
    }
    const value = this.#cell(sheet, top, left);
    if (value instanceof CellError) {
      throw value;
    }
    return value;
  }

  number(part: Part): number {
    return toNumber(this.#scalar(part()));
  }

  text(part: Part): string {
    return toText(this.#scalar(part()));
  }

  compare(left: Part, right: Part): number {
    return compare(this.#scalar(left()), this.#scalar(right()));
  }

  /** In ranges, only numbers count. */
  #numbers(parts: Part[]): number[] {
    const numbers: number[] = [];
    for (const part of parts) {
      const operand = part();
      if (!isRange(operand)) {
        numbers.push(toNumber(operand));
        continue;
      }
      for (const value of this.#cells(operand)) {
        if (value instanceof CellError) {
          throw value;
        }
        if (typeof value === "number") {
          numbers.push(value);
        }
      }
    }
    return numbers;
  }

  #truths(parts: Part[]): boolean[] {
    const truths: boolean[] = [];
    for (const part of parts) {
      const operand = part();
      if (!isRange(operand)) {
        truths.push(toTruth(operand));
        continue;
      }
      for (const value of this.#cells(operand)) {
        if (value instanceof CellError) {
          throw value;
        }
        if (typeof value === "number" || typeof value === "boolean") {
          truths.push(Boolean(value));
        }
      }
    }
    if (truths.length === 0) {
      throw new CellError("#VALUE!");
    }
    return truths;
  }

  #count(parts: Part[], counts: (value: Value | CellError) => boolean): number {
    let count = 0;
    for (const part of parts) {
      const operand = part();
      if (!isRange(operand)) {
        // What Excel counts here depends on how it reads texts.
        throw new Unknown();
      }
      for (const value of this.#cells(operand)) {
        count += counts(value) ? 1 : 0;
      }
    }
    return count;
  }

  #sumIf(where: Part, wanted: Part, what: Part = where): number {
    const [range, sums] = [where(), what()];
    if (!isRange(range) || !isRange(sums)) {
      throw new Unknown();
    }
    const holds = criterion(this.#scalar(wanted()));
    let sum = 0;
    const used = this.#grids[range.sheet];
    const bottom = Math.min(range.bottom, (used?.rows ?? 0) - 1);
    const right = Math.min(range.right, (used?.columns ?? 0) - 1);
    for (let row = range.top; row <= bottom; row += 1) {
      for (let column = range.left; column <= right; column += 1) {
        if (!holds(this.#cell(range.sheet, row, column))) {
          continue;
        }
        const value = this.#cell(
          sums.sheet,
          sums.top + row - range.top,
          sums.left + column - range.left,
        );
        if (value instanceof CellError) {
          throw value;
        }
        sum += typeof value === "number" ? value : 0;
      }
    }
    return sum;
  }

  call(name: string, parts: Part[]): Operand {
    const [first, second, third] = parts;
    const sum = (numbers: number[]): number =>
      numbers.reduce((total, number) => total + number, 0);
    if (!first) {
      throw new Unknown();
    }
    const count = parts.length;
    switch (name.toUpperCase()) {
      case "SUM":
        return finite(sum(this.#numbers(parts)));
      case "AVERAGE": {
        const numbers = this.#numbers(parts);
        if (numbers.length === 0) {
          throw new CellError("#DIV/0!");
        }
        return sum(numbers) / numbers.length;
      }
      case "MIN":
        return extreme(this.#numbers(parts), (a, b) => a < b);
      case "MAX":
        return extreme(this.#numbers(parts), (a, b) => a > b);
      case "COUNT":
        return this.#count(parts, (value) => typeof value === "number");
      case "COUNTA":
        return this.#count(parts, (value) => value !== null);
      case "ABS":
        if (count === 1) {
          return Math.abs(this.number(first));
        }
        break;
      case "ROUND":
        if (second && count === 2) {
          return finite(round(this.number(first), this.number(second)));
        }
        break;
      case "IF":
        if (second && count <= 3) {
          const isTrue = toTruth(this.#scalar(first()));
          return isTrue ? second() : third ? third() : false;
        }
        break;
      case "IFERROR":
        if (second && count === 2) {
          try {
            return this.#scalar(first());
          } catch (error) {
            if (error instanceof CellError) {
              return second();
            }
            throw error;
          }
        }
        break;
      case "AND":
        return this.#truths(parts).every(Boolean);
      case "OR":
        return this.#truths(parts).some(Boolean);
      case "NOT":
        if (count === 1) {
          return !toTruth(this.#scalar(first()));
        }
        break;
      case "SUMIF":
        if (second && count <= 3) {
          return this.#sumIf(first, second, third);
        }
        break;
      case "COUNTIF":
        if (second && count === 2) {
          return this.#count([first], criterion(this.#scalar(second())));
        }
        break;
    }
    throw new Unknown();
  }
}

function extreme(
  numbers: number[],
  isBetter: (a: number, b: number) => boolean,
): number {
  let best = numbers[0] ?? 0;
  for (const number of numbers) {
    best = isBetter(number, best) ? number : best;
  }
  return best;
}

/** Reads one formula. From the loosest to the tightest operator, as in Excel. */
class Reader {
  readonly #calculator: Calculator;
  readonly #sheet: number;
  readonly #tokens: Token[];
  #at = 0;

  constructor(calculator: Calculator, sheet: number, formula: string) {
    this.#calculator = calculator;
    this.#sheet = sheet;
    this.#tokens = tokens(formula);
  }

  read(): Operand {
    const part = this.#comparison();
    if (this.#at < this.#tokens.length) {
      throw new Unknown();
    }
    return part();
  }

  /** The next token, if it is one of these signs. */
  #sign(...signs: string[]): string | null {
    const sign = this.#tokens[this.#at]?.["sign"];
    if (sign === undefined || !signs.includes(sign)) {
      return null;
    }
    this.#at += 1;
    return sign;
  }

  #comparison(): Part {
    let left = this.#joined();
    for (;;) {
      const sign = this.#sign(...Object.keys(COMPARISONS));
      const holds = COMPARISONS[sign ?? ""];
      if (!holds) {
        return left;
      }
      const [first, second] = [left, this.#joined()];
      left = () => holds(this.#calculator.compare(first, second));
    }
  }

  #joined(): Part {
    let left = this.#sum();
    while (this.#sign("&")) {
      const [first, second] = [left, this.#sum()];
      left = () => this.#calculator.text(first) + this.#calculator.text(second);
    }
    return left;
  }

  #sum(): Part {
    return this.#numeric(["+", "-"], () => this.#product());
  }

  #product(): Part {
    return this.#numeric(["*", "/"], () => this.#power());
  }

  #power(): Part {
    return this.#numeric(["^"], () => this.#negated());
  }

  #numeric(signs: string[], next: () => Part): Part {
    let left = next();
    for (;;) {
      const sign = this.#sign(...signs);
      if (sign === null) {
        return left;
      }
      const [first, second] = [left, next()];
      left = () => {
        const a = this.#calculator.number(first);
        return calculate(sign, a, this.#calculator.number(second));
      };
    }
  }

  /** Tighter than a power: -2^2 is 4. */
  #negated(): Part {
    const sign = this.#sign("-", "+");
    if (sign === null) {
      return this.#percent();
    }
    const part = this.#negated();
    return sign === "+" ? part : () => -this.#calculator.number(part);
  }

  #percent(): Part {
    let part = this.#operand();
    while (this.#sign("%")) {
      const inner = part;
      part = () => this.#calculator.number(inner) / 100;
    }
    return part;
  }

  #operand(): Part {
    if (this.#sign("(")) {
      const part = this.#comparison();
      this.#close();
      return part;
    }
    const token = this.#tokens[this.#at];
    this.#at += 1;
    if (token?.["number"] !== undefined) {
      const number = Number(token["number"]);
      return () => number;
    }
    if (token?.["text"] !== undefined) {
      const text = token["text"].replaceAll('""', '"');
      return () => text;
    }
    if (token?.["truth"] !== undefined) {
      const isTrue = token["truth"].toLowerCase() === "true";
      return () => isTrue;
    }
    if (token?.["range"] !== undefined) {
      const name = token["quoted"]?.replaceAll("''", "'") ?? token["sheet"];
      const sheet =
        name === undefined ? this.#sheet : this.#calculator.sheet(name);
      const range = this.#calculator.range(sheet, token["range"]);
      return () => range;
    }
    if (token?.["name"] !== undefined) {
      const name = token["name"];
      const parts = this.#arguments();
      return () => this.#calculator.call(name, parts);
    }
    throw new Unknown();
  }

  #arguments(): Part[] {
    this.#at += 1;
    if (this.#sign(")")) {
      return [];
    }
    const parts: Part[] = [];
    do {
      const next = this.#tokens[this.#at]?.["sign"];
      const isEmpty = next === "," || next === ")";
      parts.push(isEmpty ? () => null : this.#comparison());
    } while (this.#sign(","));
    this.#close();
    return parts;
  }

  #close(): void {
    if (!this.#sign(")")) {
      throw new Unknown();
    }
  }
}

function calculate(sign: string, a: number, b: number): number {
  if (sign === "+") {
    return finite(a + b);
  }
  if (sign === "-") {
    return finite(a - b);
  }
  if (sign === "*") {
    return finite(a * b);
  }
  if ((sign === "/" && b === 0) || (sign === "^" && a === 0 && b < 0)) {
    throw new CellError("#DIV/0!");
  }
  if (sign === "^" && a === 0 && b === 0) {
    throw new CellError("#NUM!");
  }
  return finite(sign === "/" ? a / b : a ** b);
}
