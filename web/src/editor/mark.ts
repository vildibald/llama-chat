import type { Color } from "./colors.ts";
import type { Rect, Size } from "./geometry.ts";
import type { Stroke } from "./strokes.ts";

/** Seldom in photos. */
export const PURPLE: Color = { red: 170, green: 60, blue: 255 };
const OPACITY = 0.5;

/** What the user has marked for a model. It lies above the picture and is not a part of it. */
export class Mark {
  /** From 0 to 255 for each pixel. */
  readonly covered: Uint8Array;
  readonly element: HTMLCanvasElement;
  readonly #screen: CanvasRenderingContext2D;
  color = PURPLE;

  constructor({ width, height }: Size) {
    this.covered = new Uint8Array(width * height);
    this.element = document.createElement("canvas");
    this.element.width = width;
    this.element.height = height;
    const screen = this.element.getContext("2d");
    if (!screen) {
      throw new Error("no canvas");
    }
    this.#screen = screen;
  }

  /** Shows a part, together with a stroke that is not finished. */
  show(rect: Rect, stroke: Stroke | null, removes: boolean): void {
    const pixels = new ImageData(rect.width, rect.height);
    const { red, green, blue } = this.color;
    for (let y = 0; y < rect.height; y++) {
      for (let x = 0; x < rect.width; x++) {
        const at = (rect.y + y) * this.element.width + rect.x + x;
        const to = (y * rect.width + x) * 4;
        const value = stroke
          ? this.#with(at, stroke, removes)
          : (this.covered[at] ?? 0);
        pixels.data.set([red, green, blue, value * OPACITY], to);
      }
    }
    this.#screen.putImageData(pixels, rect.x, rect.y);
  }

  add(stroke: Stroke, removes: boolean): void {
    for (let at = 0; at < this.covered.length; at++) {
      if (stroke.covered[at]) {
        this.covered[at] = this.#with(at, stroke, removes);
      }
    }
  }

  #with(at: number, stroke: Stroke, removes: boolean): number {
    const before = this.covered[at] ?? 0;
    const drawn = stroke.covered[at] ?? 0;
    return removes ? Math.min(before, 255 - drawn) : Math.max(before, drawn);
  }
}
