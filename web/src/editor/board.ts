import { adjust, type Adjustment } from "./adjust.ts";
import { toHex } from "./colors.ts";
import { encode } from "./encode.ts";
import { clip, within, type Point, type Rect, type Size } from "./geometry.ts";
import { History } from "./history.ts";

/** What was there before a change. With another size, it is the whole picture. */
interface Step {
  size: Size;
  at: Point;
  pixels: ImageData;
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

/** The pixels: the picture, a layer for what is being drawn, and both together for the screen. */
export class Board {
  readonly #picture: CanvasRenderingContext2D;
  readonly #layer: CanvasRenderingContext2D;
  readonly #screen: CanvasRenderingContext2D;
  readonly history = new History<Step>(
    HISTORY_BYTES,
    ({ pixels }) => pixels.data.byteLength,
  );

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

  read({ x, y, width, height }: Rect): Uint8ClampedArray {
    return this.#picture.getImageData(x, y, width, height).data;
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

  /** Shows the picture with the layer. */
  show(rect: Rect, opacity = 1, erases = false): void {
    const part = clip(rect, this.size);
    if (part) {
      const { x, y, width, height } = part;
      this.#screen.clearRect(x, y, width, height);
      copy(this.#picture, this.#screen, part);
      lay(this.#layer, this.#screen, part, opacity, erases);
    }
  }

  /** Lays the layer onto the picture for good. */
  apply(rect: Rect, opacity = 1, erases = false): void {
    const part = clip(rect, this.size);
    if (part) {
      this.#remember(part);
      lay(this.#layer, this.#picture, part, opacity, erases);
    }
    this.clear();
    this.show(this.all);
  }

  adjust(by: Adjustment): void {
    this.#remember(this.all);
    const { width, height } = this.size;
    const pixels = this.#picture.getImageData(0, 0, width, height);
    adjust(pixels.data, by);
    this.#picture.putImageData(pixels, 0, 0);
    this.show(this.all);
  }

  /** Makes a new picture of the old one, such as a part of it. */
  redraw(
    size: Size,
    paint: (
      picture: CanvasRenderingContext2D,
      before: HTMLCanvasElement,
    ) => void,
  ): void {
    this.#remember(this.all);
    const before = canvas(this.size);
    copy(this.#picture, before, this.all);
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
    return encode(this.#picture.canvas, type);
  }

  /** A small copy as the base64 of a JPEG. What is transparent becomes white. */
  preview(side: number): string {
    const size = within(this.size, side);
    const small = canvas(size);
    small.fillStyle = "#ffffff";
    small.fillRect(0, 0, size.width, size.height);
    small.imageSmoothingQuality = "high";
    small.drawImage(this.#picture.canvas, 0, 0, size.width, size.height);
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

  #step(rect: Rect): Step {
    const { x, y, width, height } = rect;
    const pixels = this.#picture.getImageData(x, y, width, height);
    return { size: this.size, at: { x, y }, pixels };
  }

  #remember(rect: Rect): void {
    this.history.add(this.#step(rect));
  }

  /** Puts back what was there, and returns what is there now. */
  #swap(step: Step): Step {
    const { width, height } = this.size;
    const isSame = step.size.width === width && step.size.height === height;
    const now = this.#step(
      isSame
        ? { ...step.at, width: step.pixels.width, height: step.pixels.height }
        : this.all,
    );
    if (!isSame) {
      this.#resize(step.size);
    }
    this.#picture.putImageData(step.pixels, step.at.x, step.at.y);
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
