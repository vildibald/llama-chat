import { clip, type Rect, type Size } from "./geometry.ts";

type Read = (rect: Rect) => Uint8ClampedArray;

/**
 * A blurred picture. It is made of the averages of large cells only, so nothing smaller than a cell
 * is left in it that someone could bring back.
 */
export class Blur {
  readonly #cells = new Map<number, [number, number, number, number]>();
  readonly #size: Size;
  readonly #cell: number;
  readonly #read: Read;

  constructor(size: Size, cell: number, read: Read) {
    this.#size = size;
    this.#cell = Math.max(2, Math.round(cell));
    this.#read = read;
  }

  /** The average of a cell. Transparent pixels have no color, so they count less. */
  #average(column: number, row: number): [number, number, number, number] {
    const cell = this.#cell;
    const { width, height } = this.#size;
    const x = Math.min(Math.max(0, column), Math.ceil(width / cell) - 1);
    const y = Math.min(Math.max(0, row), Math.ceil(height / cell) - 1);
    const key = y * width + x;
    const known = this.#cells.get(key);
    if (known) {
      return known;
    }
    const square = { x: x * cell, y: y * cell, width: cell, height: cell };
    const pixels = this.#read(clip(square, this.#size) ?? square);
    let [red, green, blue, alpha] = [0, 0, 0, 0];
    for (let at = 0; at < pixels.length; at += 4) {
      const weight = pixels[at + 3] ?? 0;
      red += (pixels[at] ?? 0) * weight;
      green += (pixels[at + 1] ?? 0) * weight;
      blue += (pixels[at + 2] ?? 0) * weight;
      alpha += weight;
    }
    const by = Math.max(1, alpha);
    const count = Math.max(1, pixels.length / 4);
    const average: [number, number, number, number] = [
      red / by,
      green / by,
      blue / by,
      alpha / count,
    ];
    this.#cells.set(key, average);
    return average;
  }

  /** The color at a pixel, between those of the four nearest cells. */
  at(x: number, y: number): [number, number, number, number] {
    const cell = this.#cell;
    const [u, v] = [(x + 0.5) / cell - 0.5, (y + 0.5) / cell - 0.5];
    const [column, row] = [Math.floor(u), Math.floor(v)];
    const [s, t] = [u - column, v - row];
    const sum: [number, number, number, number] = [0, 0, 0, 0];
    for (const [dx, dy, share] of [
      [0, 0, (1 - s) * (1 - t)],
      [1, 0, s * (1 - t)],
      [0, 1, (1 - s) * t],
      [1, 1, s * t],
    ] as const) {
      const [red, green, blue, alpha] = this.#average(column + dx, row + dy);
      sum[0] += red * alpha * share;
      sum[1] += green * alpha * share;
      sum[2] += blue * alpha * share;
      sum[3] += alpha * share;
    }
    const by = sum[3] || 1;
    return [sum[0] / by, sum[1] / by, sum[2] / by, sum[3]];
  }
}
