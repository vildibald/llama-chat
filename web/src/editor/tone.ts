import type { Size } from "./geometry.ts";

/** More is not a shift of the tone, but something else in the picture. */
const MOST_DIFFERENCE = 64;
const MOST_SHIFT = 24;
const CELLS = 64;
const ROUNDS = 400;

/**
 * Gives what a model has made the tone of its surroundings. Models return the whole picture a little
 * lighter, darker or in other colors, which shows the shape of the mark. How much is measured around
 * the mark, where nothing should have changed, and continued smoothly into it. Changes `made`. All
 * have the same size, and `cover` is 0 outside of the mark.
 */
export function matchTone(
  made: Uint8ClampedArray,
  original: Uint8ClampedArray,
  cover: Uint8Array,
  { width, height }: Size,
): void {
  const side = Math.max(4, Math.ceil(Math.max(width, height) / CELLS));
  const columns = Math.ceil(width / side);
  const rows = Math.ceil(height / side);
  const counts = new Uint32Array(columns * rows);
  const shifts = [0, 1, 2].map(() => new Float32Array(columns * rows));
  const difference = (at: number, color: number): number =>
    (original[at * 4 + color] ?? 0) - (made[at * 4 + color] ?? 0);
  for (let at = 0; at < cover.length; at++) {
    const isSame = (color: number): boolean =>
      Math.abs(difference(at, color)) < MOST_DIFFERENCE;
    if (cover[at] === 0 && isSame(0) && isSame(1) && isSame(2)) {
      const row = Math.floor(at / width / side);
      const cell = row * columns + Math.floor((at % width) / side);
      counts[cell] = (counts[cell] ?? 0) + 1;
      shifts.forEach((shift, color) => {
        shift[cell] = (shift[cell] ?? 0) + difference(at, color);
      });
    }
  }
  // A few pixels would say more about the grain than about the tone.
  const isKnown = Array.from(counts, (count) => count >= (side * side) / 4);
  if (!isKnown.includes(true)) {
    return;
  }
  for (const shift of shifts) {
    shift.forEach((sum, cell) => {
      const mean = sum / Math.max(1, counts[cell] ?? 0);
      shift[cell] = Math.min(MOST_SHIFT, Math.max(-MOST_SHIFT, mean));
    });
    fill(shift, isKnown, columns, rows);
  }

  for (let y = 0; y < height; y++) {
    const top = Math.min(rows - 1, Math.max(0, (y + 0.5) / side - 0.5));
    const row = Math.floor(top);
    const below = Math.min(rows - 1, row + 1);
    for (let x = 0; x < width; x++) {
      const at = y * width + x;
      if (cover[at] === 0) {
        continue;
      }
      const left = Math.min(columns - 1, Math.max(0, (x + 0.5) / side - 0.5));
      const column = Math.floor(left);
      const right = Math.min(columns - 1, column + 1);
      shifts.forEach((shift, color) => {
        const between = (line: number): number =>
          (shift[line * columns + column] ?? 0) * (1 - left + column) +
          (shift[line * columns + right] ?? 0) * (left - column);
        const change =
          between(row) * (1 - top + row) + between(below) * (top - row);
        made[at * 4 + color] = (made[at * 4 + color] ?? 0) + change;
      });
    }
  }
}

/** Continues the known cells into the others, each of which becomes the mean of its neighbors. */
function fill(
  values: Float32Array,
  isKnown: boolean[],
  columns: number,
  rows: number,
): void {
  const known = values.filter((_, cell) => isKnown[cell]);
  const mean = known.reduce((sum, value) => sum + value, 0) / known.length;
  const open = [...isKnown.keys()].filter((cell) => !isKnown[cell]);
  for (const cell of open) {
    values[cell] = mean;
  }
  for (let round = 0; round < ROUNDS; round++) {
    for (const cell of open) {
      const own = values[cell] ?? 0;
      const x = cell % columns;
      const y = Math.floor(cell / columns);
      const sum =
        (x > 0 ? (values[cell - 1] ?? 0) : own) +
        (x < columns - 1 ? (values[cell + 1] ?? 0) : own) +
        (y > 0 ? (values[cell - columns] ?? 0) : own) +
        (y < rows - 1 ? (values[cell + columns] ?? 0) : own);
      values[cell] = sum / 4;
    }
  }
}
