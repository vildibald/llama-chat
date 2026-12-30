import { adjust, type Adjustment } from "./adjust.ts";
import { toHex } from "./colors.ts";
import { encode } from "./encode.ts";
import {
  clip,
  union,
  within,
  type Point,
  type Rect,
  type Size,
} from "./geometry.ts";
import { History } from "./history.ts";
import { meets, paintLabel, rectOf, toBake, type Label } from "./labels.ts";

/** What was there before a change. With another size, it is the whole picture. */
interface Step {
  size: Size;
  at: Point;
  /** Null if only the labels have changed. */
  pixels: ImageData | null;
  labels: readonly Label[];
}

/** Phones have less memory, and Safari closes a page that takes too much. */
const HISTORY_BYTES = matchMedia("(pointer: coarse)").matches
  ? 96 << 20
  : 320 << 20;

function canvas({ width, height }: Size): CanvasRenderingContext2D {
  const element = document.createElement("canvas");
  element.width = width;
  element.height = height;
  // Pixels are read after every stroke, which is slow in the memory of a graphics card.
  const context = element.getContext("2d", { willReadFrequently: true });
  if (!context) {
    throw new Error("no canvas");
  }
  return context;
}

/**
 * The pixels: the picture, a layer for what is being drawn, and both together for the screen. The
 * labels lie between them. The picture itself does not have them until something changes them.
 */
export class Board {
  readonly #picture: CanvasRenderingContext2D;
  readonly #layer: CanvasRenderingContext2D;
  readonly #screen: CanvasRenderingContext2D;
  readonly history = new History<Step>(
    HISTORY_BYTES,
    ({ pixels }) => pixels?.data.byteLength ?? 0,
  );
  #labels: readonly Label[] = [];
  /** The label that is being typed, which the page shows itself. */
  #hidden: number | null = null;

  constructor(source: CanvasImageSource | null, size: Size) {
    this.#picture = canvas(size);
    this.#layer = canvas(size);
    this.#screen = canvas(size);
    if (source) {
      this.#picture.imageSmoothingQuality = "high";
      this.#picture.drawImage(source, 0, 0, size.width, size.height);
    }
    this.show(this.all);
  }

  /** For the page. */
  get element(): HTMLCanvasElement {
    return this.#screen.canvas;
  }

  get size(): Size {
    const { width, height } = this.#picture.canvas;
    return { width, height };
  }

  get all(): Rect {
    return { x: 0, y: 0, ...this.size };
  }

  get labels(): readonly Label[] {
    return this.#labels;
  }

  /** Shows other labels, without a step that can be undone. */
  setLabels(labels: readonly Label[], hidden: number | null = null): void {
    this.#labels = labels;
    this.#hidden = hidden;
    this.show(this.all);
  }

  /** Makes a step of what was done to the labels. */
  rememberLabels(before: readonly Label[]): void {
    const at = { x: 0, y: 0 };
    this.history.add({ size: this.size, at, pixels: null, labels: before });
  }

  /** The pixels with the labels. */
  read(rect: Rect): Uint8ClampedArray {
    const { x, y, width, height } = rect;
    if (!this.#labels.some((label) => meets(rectOf(label), rect))) {
      return this.#picture.getImageData(x, y, width, height).data;
    }
    const part = canvas(rect);
    part.translate(-x, -y);
    part.drawImage(this.#picture.canvas, 0, 0);
    this.#paintLabels(part, rect);
    return part.getImageData(0, 0, width, height).data;
  }

  /** The color of a pixel, or null outside of the picture. */
  colorAt({ x, y }: Point): { color: string; opacity: number } | null {
    const at = { x: Math.floor(x), y: Math.floor(y), width: 1, height: 1 };
    if (!clip(at, this.size)) {
      return null;
    }
    const [red = 0, green = 0, blue = 0, alpha = 0] = this.read(at);
    return {
      color: toHex({ red, green, blue }),
      opacity: Math.round((alpha / 255) * 100) / 100,
    };
  }

  /** Replaces a part of the layer. */
  put(rect: Rect, pixels: Uint8ClampedArray<ArrayBuffer>): void {
    const data = new ImageData(pixels, rect.width, rect.height);
    this.#layer.putImageData(data, rect.x, rect.y);
  }

  /** Draws the layer anew. */
  draw(paint: (layer: CanvasRenderingContext2D) => void): void {
    this.clear();
    this.#layer.save();
    paint(this.#layer);
    this.#layer.restore();
  }

  clear(): void {
    this.#layer.clearRect(0, 0, this.size.width, this.size.height);
  }

  /** Shows the picture with the labels and the layer. */
  show(rect: Rect, opacity = 1, erases = false): void {
    const part = clip(rect, this.size);
    if (part) {
      const { x, y, width, height } = part;
      this.#screen.clearRect(x, y, width, height);
      copy(this.#picture, this.#screen, part);
      this.#paintLabels(this.#screen, part);
      lay(this.#layer, this.#screen, part, opacity, erases);
    }
  }

  /** Lays the layer onto the picture for good, and with it the labels that it touches. */
  apply(rect: Rect, opacity = 1, erases = false): void {
    const part = clip(rect, this.size);
    if (part) {
      const rects = this.#labels.map((label) => rectOf(label));
      const found = toBake(rects, (label) => this.#isDrawnOn(label, part));
      const baked = rects.filter((_, at) => found.has(at));
      this.#remember(clip(baked.reduce(cover, part), this.size) ?? part);
      this.#labels.forEach((label, at) => {
        if (found.has(at)) {
          paintLabel(this.#picture, label);
        }
      });
      this.#labels = this.#labels.filter((_, at) => !found.has(at));
      lay(this.#layer, this.#picture, part, opacity, erases);
    }
    this.clear();
    this.show(this.all);
  }

  adjust(by: Adjustment): void {
    this.#remember(this.all);
    this.#paintLabels(this.#picture, this.all);
    this.#labels = [];
    const { width, height } = this.size;
    const pixels = this.#picture.getImageData(0, 0, width, height);
    adjust(pixels.data, by);
    this.#picture.putImageData(pixels, 0, 0);
    this.show(this.all);
  }

  /**
   * Makes a new picture of the old one, such as a part of it. Without new labels, those that are
   * there become part of the picture first.
   */
  redraw(
    size: Size,
    paint: (
      picture: CanvasRenderingContext2D,
      before: HTMLCanvasElement,
    ) => void,
    labels: readonly Label[] | null = null,
  ): void {
    this.#remember(this.all);
    const before = canvas(this.size);
    copy(this.#picture, before, this.all);
    if (!labels) {
      this.#paintLabels(before, this.all);
    }
    this.#labels = labels ?? [];
    this.#resize(size);
    this.#picture.save();
    this.#picture.imageSmoothingQuality = "high";
    paint(this.#picture, before.canvas);
    this.#picture.restore();
    this.show(this.all);
  }

  undo(): void {
    this.history.undo((step) => this.#swap(step));
  }

  redo(): void {
    this.history.redo((step) => this.#swap(step));
  }

  async toBlob(type: "image/png" | "image/jpeg"): Promise<Blob> {
    return encode(this.#flat(), type);
  }

  /** A small copy as the base64 of a JPEG. What is transparent becomes white. */
  preview(side: number): string {
    const size = within(this.size, side);
    const small = canvas(size);
    small.fillStyle = "#ffffff";
    small.fillRect(0, 0, size.width, size.height);
    small.imageSmoothingQuality = "high";
    small.drawImage(this.#flat(), 0, 0, size.width, size.height);
    return small.canvas.toDataURL("image/jpeg").split(",")[1] ?? "";
  }

  isOpaque(): boolean {
    const pixels = this.read(this.all);
    for (let at = 3; at < pixels.length; at += 4) {
      if (pixels[at] !== 255) {
        return false;
      }
    }
    return true;
  }

  /** The picture with its labels. */
  #flat(): HTMLCanvasElement {
    if (this.#labels.length === 0) {
      return this.#picture.canvas;
    }
    const flat = canvas(this.size);
    copy(this.#picture, flat, this.all);
    this.#paintLabels(flat, this.all);
    return flat.canvas;
  }

  /** Paints the labels, but nothing outside of a part. */
  #paintLabels(to: CanvasRenderingContext2D, part: Rect): void {
    const labels = this.#labels.filter(
      (label) => label.id !== this.#hidden && meets(rectOf(label), part),
    );
    if (labels.length > 0) {
      to.save();
      to.beginPath();
      to.rect(part.x, part.y, part.width, part.height);
      to.clip();
      labels.forEach((label) => paintLabel(to, label));
      to.restore();
    }
  }

  /** Whether there is something of the layer above a label. */
  #isDrawnOn(label: Rect, part: Rect): boolean {
    const inside = clip(label, this.size);
    if (!inside || !meets(inside, part)) {
      return false;
    }
    const { x, y, width, height } = inside;
    const pixels = this.#layer.getImageData(x, y, width, height).data;
    for (let at = 3; at < pixels.length; at += 4) {
      if (pixels[at] !== 0) {
        return true;
      }
    }
    return false;
  }

  #step(rect: Rect): Step {
    const { x, y, width, height } = rect;
    const pixels = this.#picture.getImageData(x, y, width, height);
    return { size: this.size, at: { x, y }, pixels, labels: this.#labels };
  }

  #remember(rect: Rect): void {
    this.history.add(this.#step(rect));
  }

  /** Puts back what was there, and returns what is there now. */
  #swap(step: Step): Step {
    const { size, at, pixels, labels } = step;
    const { width, height } = this.size;
    let now: Step;
    if (!pixels) {
      now = { ...step, labels: this.#labels };
    } else if (size.width === width && size.height === height) {
      now = this.#step({ ...at, width: pixels.width, height: pixels.height });
    } else {
      now = this.#step(this.all);
      this.#resize(size);
    }
    if (pixels) {
      this.#picture.putImageData(pixels, at.x, at.y);
    }
    this.#labels = labels;
    this.show(this.all);
    return now;
  }

  /** Empties the canvases as well. */
  #resize({ width, height }: Size): void {
    for (const context of [this.#picture, this.#layer, this.#screen]) {
      context.canvas.width = width;
      context.canvas.height = height;
    }
  }
}

const cover = (a: Rect, b: Rect): Rect => union(a, b) ?? a;

function copy(
  from: CanvasRenderingContext2D,
  to: CanvasRenderingContext2D,
  { x, y, width, height }: Rect,
): void {
  to.drawImage(from.canvas, x, y, width, height, x, y, width, height);
}

function lay(
  from: CanvasRenderingContext2D,
  to: CanvasRenderingContext2D,
  rect: Rect,
  opacity: number,
  erases: boolean,
): void {
  to.save();
  to.globalAlpha = opacity;
  to.globalCompositeOperation = erases ? "destination-out" : "source-over";
  copy(from, to, rect);
  to.restore();
}
