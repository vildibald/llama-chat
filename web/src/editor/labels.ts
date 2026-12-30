import { around, clip, type Point, type Rect, type Size } from "./geometry.ts";

/** Text that lies above the picture and can still be changed. */
export interface Label extends Point {
  id: number;
  text: string;
  /** Of the letters, in pixels of the picture. */
  size: number;
  color: string;
  opacity: number;
}

/** The width of one line. */
export type Measure = (line: string, size: number) => number;

export const MAX_LETTERS = 800;
export const LINE_HEIGHT = 1.25;
export const FONT = "system-ui, sans-serif";
export const FONT_WEIGHT = 600;
/** Letters can be larger than their line, by this part of their size. */
export const MARGIN = 1 / 3;

const fontOf = (size: number): string => `${FONT_WEIGHT} ${size}px ${FONT}`;

let ruler: CanvasRenderingContext2D | null = null;

function measure(line: string, size: number): TextMetrics | null {
  ruler ??= document.createElement("canvas").getContext("2d");
  if (!ruler) {
    return null;
  }
  ruler.font = fontOf(size);
  return ruler.measureText(line);
}

const measureLine: Measure = (line, size) => measure(line, size)?.width ?? 0;

/** How far the letters stand below the top of their line. */
export function baseOf(size: number): number {
  const metrics = measure("", size);
  const above = metrics?.fontBoundingBoxAscent ?? size;
  const below = metrics?.fontBoundingBoxDescent ?? 0;
  return (size * LINE_HEIGHT + above - below) / 2;
}

/** The lines of the text, not in whole pixels. */
export function boxOf(
  { x, y, text, size }: Label,
  measure: Measure = measureLine,
): Rect {
  const lines = text.split("\n");
  return {
    x,
    y,
    width: Math.max(...lines.map((line) => measure(line, size))),
    height: lines.length * size * LINE_HEIGHT,
  };
}

/** Everything that the letters can touch. */
export function rectOf(label: Label, measure: Measure = measureLine): Rect {
  const { x, y, width, height } = boxOf(label, measure);
  const corners = [
    { x, y },
    { x: x + width, y: y + height },
  ];
  return around(corners, label.size * MARGIN);
}

/** Where the cursor is, if so many characters are before it. */
export function caretOf(
  label: Label,
  before: number,
  measure: Measure = measureLine,
): Rect {
  const lines = label.text.slice(0, before).split("\n");
  const height = label.size * LINE_HEIGHT;
  return {
    x: label.x + measure(lines.at(-1) ?? "", label.size),
    y: label.y + (lines.length - 1) * height,
    width: 0,
    height,
  };
}

/** The label at a point. The last one lies above the others. */
export function findLabel(
  labels: readonly Label[],
  { x, y }: Point,
  reach: number,
  measure: Measure = measureLine,
): Label | null {
  return (
    labels.findLast((label) => {
      const box = boxOf(label, measure);
      return (
        x >= box.x - reach &&
        y >= box.y - reach &&
        x <= box.x + box.width + reach &&
        y <= box.y + box.height + reach
      );
    }) ?? null
  );
}

/** Moves a label, but a part of it stays in the picture, where it can be found again. */
export function moveLabel(
  label: Label,
  by: Point,
  picture: Size,
  measure: Measure = measureLine,
): Label {
  const { width, height } = boxOf(label, measure);
  const limit = (value: number, length: number, side: number): number => {
    const rest = Math.min(label.size, length, side) / 2;
    return Math.min(side - rest, Math.max(rest - length, value));
  };
  return {
    ...label,
    x: limit(label.x + by.x, width, picture.width),
    y: limit(label.y + by.y, height, picture.height),
  };
}

/** Changes the size of the letters, as if the lower right corner was dragged. */
export function scaleLabel(
  label: Label,
  by: Point,
  measure: Measure = measureLine,
): Label {
  const { width, height } = boxOf(label, measure);
  const share =
    (by.x * width + by.y * height) / Math.max(1, width ** 2 + height ** 2);
  const size = Math.round(label.size * (1 + share));
  return { ...label, size: Math.min(MAX_LETTERS, Math.max(1, size)) };
}

/** The labels of a picture of which only a part is left. */
export function cropLabels(
  labels: readonly Label[],
  { x, y, width, height }: Rect,
  measure: Measure = measureLine,
): Label[] {
  return labels
    .map((label) => ({ ...label, x: label.x - x, y: label.y - y }))
    .filter((label) => clip(rectOf(label, measure), { width, height }));
}

/** The labels of a picture with another size, or null if they would have to be stretched. */
export function resizeLabels(
  labels: readonly Label[],
  from: Size,
  to: Size,
): Label[] | null {
  const [across, down] = [to.width / from.width, to.height / from.height];
  // Sides are whole pixels, so the proportions are never exact.
  const isEven =
    Math.abs(to.height - from.height * across) <= 1 ||
    Math.abs(to.width - from.width * down) <= 1;
  return isEven
    ? labels.map((label) => ({
        ...label,
        x: label.x * across,
        y: label.y * down,
        size: label.size * across,
      }))
    : null;
}

export const meets = (a: Rect, b: Rect): boolean =>
  a.x < b.x + b.width &&
  b.x < a.x + a.width &&
  a.y < b.y + b.height &&
  b.y < a.y + a.height;

/**
 * Which labels become part of the picture, by their place in the list. What lies below one of them
 * has to come along, because it would be above it afterwards.
 */
export function toBake(
  rects: readonly Rect[],
  isTouched: (rect: Rect) => boolean,
): Set<number> {
  const found = new Set<number>();
  for (const [at, rect] of [...rects.entries()].reverse()) {
    const isBelow = [...found].some((above) => {
      const other = rects[above];
      return other !== undefined && meets(rect, other);
    });
    if (isBelow || isTouched(rect)) {
      found.add(at);
    }
  }
  return found;
}

export function paintLabel(
  context: CanvasRenderingContext2D,
  label: Label,
): void {
  const { x, y, text, size, color, opacity } = label;
  const rect = rectOf(label);
  context.save();
  // Undoing brings back only this part.
  context.beginPath();
  context.rect(rect.x, rect.y, rect.width, rect.height);
  context.clip();
  context.font = fontOf(size);
  context.textBaseline = "alphabetic";
  context.fillStyle = color;
  context.globalAlpha = opacity;
  const height = size * LINE_HEIGHT;
  const base = baseOf(size);
  text.split("\n").forEach((line, index) => {
    context.fillText(line, x, y + index * height + base);
  });
  context.restore();
}
