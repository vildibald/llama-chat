import type { Color } from "./colors.ts";
import { around, clip, type Point, type Rect, type Size } from "./geometry.ts";

export interface Tip {
  /** The diameter in pixels of the picture. */
  size: number;
  /** From 0, a hard edge, to 1, which fades from the middle on. */
  softness: number;
}

/** How much a tip covers at this distance from its middle, from 0 to 1. */
export function cover(distance: number, { size, softness }: Tip): number {
  const radius = size / 2;
  // Half a pixel on each side keeps a hard edge smooth.
  const inner = Math.min(radius * (1 - softness), radius - 0.5);
  const outer = radius + 0.5;
  if (distance <= inner) {
    return 1;
  }
  if (distance >= outer) {
    return 0;
  }
  const t = (outer - distance) / (outer - inner);
  return t * t * (3 - 2 * t);
}

/**
 * What one stroke covers. Each pixel has the most that any part of the stroke gives it, so a stroke
 * that crosses itself does not get darker there.
 */
export class Stroke {
  readonly covered: Uint8Array;
  readonly #size: Size;
  readonly #tip: Tip;
  #last: Point | null = null;

  constructor(size: Size, tip: Tip) {
    this.#size = size;
    this.#tip = tip;
    this.covered = new Uint8Array(size.width * size.height);
  }

  /** Draws on to a point. Returns what may have changed. */
  add(point: Point): Rect | null {
    const from = this.#last ?? point;
    this.#last = point;
    const reach = this.#tip.size / 2 + 1;
    const rect = clip(around([from, point], reach), this.#size);
    if (!rect) {
      return null;
    }
    const [dx, dy] = [point.x - from.x, point.y - from.y];
    const length = dx * dx + dy * dy;
    for (let y = rect.y; y < rect.y + rect.height; y++) {
      for (let x = rect.x; x < rect.x + rect.width; x++) {
        const [px, py] = [x + 0.5 - from.x, y + 0.5 - from.y];
        const along =
          length === 0
            ? 0
            : Math.min(1, Math.max(0, (px * dx + py * dy) / length));
        const distance = Math.hypot(px - along * dx, py - along * dy);
        if (distance < reach) {
          const at = y * this.#size.width + x;
          const value = Math.round(cover(distance, this.#tip) * 255);
          if (value > (this.covered[at] ?? 0)) {
            this.covered[at] = value;
          }
        }
      }
    }
    return rect;
  }

  /** The pixels of a part in one color. */
  tint(
    rect: Rect,
    { red, green, blue }: Color,
  ): Uint8ClampedArray<ArrayBuffer> {
    const pixels = new Uint8ClampedArray(rect.width * rect.height * 4);
    this.each(rect, (at, to) => {
      pixels[to] = red;
      pixels[to + 1] = green;
      pixels[to + 2] = blue;
      pixels[to + 3] = this.covered[at] ?? 0;
    });
    return pixels;
  }

  /** Goes through the pixels of a part: their place in the picture, and in the bytes of the part. */
  each(rect: Rect, visit: (at: number, to: number) => void): void {
    for (let y = 0; y < rect.height; y++) {
      for (let x = 0; x < rect.width; x++) {
        visit(
          (rect.y + y) * this.#size.width + rect.x + x,
          (y * rect.width + x) * 4,
        );
      }
    }
  }
}
