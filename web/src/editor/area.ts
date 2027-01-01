import type { Color } from "./colors.ts";
import type { Rect, Size } from "./geometry.ts";

/** Models work badly on small pictures, and engines fail with large ones. */
const FEWEST_PIXELS = 1024 * 1024;
const MOST_PIXELS = 1536 * 1536;
const LONGEST_SIDE = 2048;
/** Engines cut off what does not fit into this grid, which would move the picture. */
const GRID = 32;
/** The smallest cut-out, so that the model sees where it is. */
const LEAST_CUT = 384;

/** What is marked, or null if nothing is. */
export function markedRect(
  mark: Uint8Array,
  { width, height }: Size,
): Rect | null {
  let [left, top, right, bottom] = [width, height, -1, -1];
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      if (mark[y * width + x]) {
        left = Math.min(left, x);
        right = Math.max(right, x);
        top = Math.min(top, y);
        bottom = y;
      }
    }
  }
  return right < 0
    ? null
    : { x: left, y: top, width: right - left + 1, height: bottom - top + 1 };
}

/** The part of the picture that the model gets: the mark with its surroundings. */
export function cutAround(mark: Rect, picture: Size): Rect {
  const margin = Math.ceil(Math.max(mark.width, mark.height) / 2);
  const cut = (at: number, length: number, most: number): [number, number] => {
    const wanted = Math.min(most, Math.max(LEAST_CUT, length + 2 * margin));
    const begin = Math.round(at + length / 2 - wanted / 2);
    return [Math.min(most - wanted, Math.max(0, begin)), wanted];
  };
  const [x, width] = cut(mark.x, mark.width, picture.width);
  const [y, height] = cut(mark.y, mark.height, picture.height);
  return { x, y, width, height };
}

/** The size in which a model works on a picture, in nearly the same proportions. */
export function sizeForModel({ width, height }: Size): Size {
  const pixels = width * height;
  // Such as 1216x832, which is a usual size.
  const isSmall = pixels < FEWEST_PIXELS * 0.9;
  const goal = isSmall ? FEWEST_PIXELS : Math.min(pixels, MOST_PIXELS);
  const scale = Math.min(
    Math.sqrt(goal / pixels),
    LONGEST_SIDE / Math.max(width, height),
  );
  const side = (length: number): number =>
    Math.max(GRID, Math.round((length * scale) / GRID) * GRID);
  return { width: side(width), height: side(height) };
}

/**
 * How much of the result each pixel of the cut-out gets, from 0 to 255. That is a little more than
 * the mark, because marks are often drawn too small, and it fades out at the edge. `further` makes it
 * larger by so many pixels.
 */
export function soften(
  distances: Float32Array,
  marked: Rect,
  further = 0,
): Uint8Array {
  const side = Math.max(marked.width, marked.height);
  const grown = Math.min(48, Math.max(4, side * 0.04)) + further;
  const fading = Math.min(64, Math.max(12, side * 0.06));
  const cover = new Uint8Array(distances.length);
  for (let at = 0; at < cover.length; at++) {
    const distance = distances[at] ?? Infinity;
    const t = Math.min(1, Math.max(0, 1 - (distance - grown) / fading));
    cover[at] = Math.round(t * t * (3 - 2 * t) * 255);
  }
  return cover;
}

/** How far each pixel of the cut-out is from the mark, nearly. */
export function distancesTo(
  mark: Uint8Array,
  picture: Size,
  { x: left, y: top, width, height }: Rect,
): Float32Array {
  // With a border, so that every pixel has all neighbors. Large pictures have millions of them.
  const line = width + 2;
  const found = new Float32Array(line * (height + 2)).fill(Infinity);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      if ((mark[(top + y) * picture.width + left + x] ?? 0) > 127) {
        found[(y + 1) * line + x + 1] = 0;
      }
    }
  }
  // Once from the left upper corner and once back, each pixel by its neighbors.
  const near = (at: number): number => found[at] ?? Infinity;
  const pass = (from: number, to: number, step: 1 | -1): void => {
    for (let at = from; at !== to; at += step) {
      const column = at % line;
      if (column > 0 && column <= width) {
        const before = at - step * line;
        const straight = Math.min(near(at - step), near(before)) + 1;
        const across =
          Math.min(near(before - 1), near(before + 1)) + Math.SQRT2;
        found[at] = Math.min(near(at), straight, across);
      }
    }
  };
  const [first, last] = [line + 1, line * (height + 1) - 2];
  pass(first, last + 1, 1);
  pass(last, first - 1, -1);
  const distances = new Float32Array(width * height);
  for (let y = 0; y < height; y++) {
    const begin = (y + 1) * line + 1;
    distances.set(found.subarray(begin, begin + width), y * width);
  }
  return distances;
}

/** The mask as OpenAI has it: what is transparent may change. */
export function toMask(cover: Uint8Array): Uint8ClampedArray<ArrayBuffer> {
  const pixels = new Uint8ClampedArray(cover.length * 4).fill(255);
  cover.forEach((value, at) => {
    if (value > 0) {
      pixels[at * 4 + 3] = 0;
    }
  });
  return pixels;
}

/** One color wherever only the result will be seen, so without the edge that fades out. */
export function toPlate(
  cover: Uint8Array,
  { red, green, blue }: Color,
): Uint8ClampedArray<ArrayBuffer> {
  const pixels = new Uint8ClampedArray(cover.length * 4);
  cover.forEach((value, at) => {
    if (value === 255) {
      pixels.set([red, green, blue, 255], at * 4);
    }
  });
  return pixels;
}
