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
 * the mark, because marks are often drawn too small, and it fades out at the edge.
 */
export function soften(
  mark: Uint8Array,
  picture: Size,
  marked: Rect,
  cut: Rect,
): Uint8Array {
  const side = Math.max(marked.width, marked.height);
  const grown = Math.min(48, Math.max(4, side * 0.04));
  const fading = Math.min(64, Math.max(6, side * 0.06));
  const distances = distancesTo(mark, picture, cut);
  return Uint8Array.from(distances, (distance) => {
    const t = Math.min(1, Math.max(0, 1 - (distance - grown) / fading));
    return Math.round(t * t * (3 - 2 * t) * 255);
  });
}

/** How far each pixel of the cut-out is from the mark, nearly. */
function distancesTo(
  mark: Uint8Array,
  picture: Size,
  { x: left, y: top, width, height }: Rect,
): Float32Array {
  const found = new Float32Array(width * height).fill(Infinity);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      if ((mark[(top + y) * picture.width + left + x] ?? 0) > 127) {
        found[y * width + x] = 0;
      }
    }
  }
  // Once from the left upper corner and once back, each pixel by its neighbors.
  const pass = (step: 1 | -1): void => {
    for (let row = 0; row < height; row++) {
      const y = step === 1 ? row : height - 1 - row;
      for (let column = 0; column < width; column++) {
        const x = step === 1 ? column : width - 1 - column;
        let least = found[y * width + x] ?? Infinity;
        for (const [dx, dy, length] of [
          [-step, 0, 1],
          [0, -step, 1],
          [-step, -step, Math.SQRT2],
          [step, -step, Math.SQRT2],
        ] as const) {
          const [nx, ny] = [x + dx, y + dy];
          if (nx >= 0 && nx < width && ny >= 0 && ny < height) {
            least = Math.min(
              least,
              (found[ny * width + nx] ?? Infinity) + length,
            );
          }
        }
        found[y * width + x] = least;
      }
    }
  };
  pass(1);
  pass(-1);
  return found;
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

/** One color wherever the result will be seen. */
export function toPlate(
  cover: Uint8Array,
  { red, green, blue }: Color,
): Uint8ClampedArray<ArrayBuffer> {
  const pixels = new Uint8ClampedArray(cover.length * 4);
  cover.forEach((value, at) => {
    if (value > 0) {
      pixels.set([red, green, blue, 255], at * 4);
    }
  });
  return pixels;
}
