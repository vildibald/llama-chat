import { around, type Point, type Rect } from "./geometry.ts";

export type ShapeKind = "line" | "arrow" | "rectangle" | "ellipse";

export interface Shape {
  kind: ShapeKind;
  from: Point;
  to: Point;
  /** Of the line. */
  width: number;
  filled: boolean;
}

/** Makes squares and circles, and lines in steps of 45 degrees. */
export function straighten(kind: ShapeKind, from: Point, to: Point): Point {
  const [dx, dy] = [to.x - from.x, to.y - from.y];
  if (kind === "rectangle" || kind === "ellipse") {
    const side = Math.max(Math.abs(dx), Math.abs(dy));
    return {
      x: from.x + (dx < 0 ? -side : side),
      y: from.y + (dy < 0 ? -side : side),
    };
  }
  const step = Math.PI / 4;
  const angle = Math.round(Math.atan2(dy, dx) / step) * step;
  const length = Math.hypot(dx, dy);
  return {
    x: from.x + Math.cos(angle) * length,
    y: from.y + Math.sin(angle) * length,
  };
}

/** The head of an arrow: its tip and both other corners, and where the line has to end. */
export function arrowHead({ from, to, width }: Shape): {
  corners: [Point, Point, Point];
  end: Point;
} {
  const distance = Math.hypot(to.x - from.x, to.y - from.y) || 1;
  const [ux, uy] = [(to.x - from.x) / distance, (to.y - from.y) / distance];
  const length = Math.min(distance, Math.max(8, width * 4));
  const half = length * 0.45;
  const [x, y] = [to.x - ux * length, to.y - uy * length];
  return {
    corners: [
      to,
      { x: x - uy * half, y: y + ux * half },
      { x: x + uy * half, y: y - ux * half },
    ],
    // Inside of the head, so that there is no gap.
    end: { x: to.x - ux * length * 0.8, y: to.y - uy * length * 0.8 },
  };
}

/** What a shape can touch. */
export function boundsOf(shape: Shape): Rect {
  const points = [shape.from, shape.to];
  if (shape.kind === "arrow") {
    points.push(...arrowHead(shape).corners);
  }
  return around(points, shape.width / 2 + 2);
}
