export interface Point {
  x: number;
  y: number;
}

export interface Size {
  width: number;
  height: number;
}

/** Whole pixels of a picture. */
export interface Rect extends Point, Size {}

/** The smallest rectangle of whole pixels around the points, with a margin. */
export function around(points: Point[], margin = 0): Rect {
  const xs = points.map(({ x }) => x);
  const ys = points.map(({ y }) => y);
  const x = Math.floor(Math.min(...xs) - margin);
  const y = Math.floor(Math.min(...ys) - margin);
  return {
    x,
    y,
    width: Math.ceil(Math.max(...xs) + margin) - x,
    height: Math.ceil(Math.max(...ys) + margin) - y,
  };
}

/** The part inside of a picture, or null if there is none. */
export function clip(rect: Rect, { width, height }: Size): Rect | null {
  const x = Math.max(0, rect.x);
  const y = Math.max(0, rect.y);
  const right = Math.min(width, rect.x + rect.width);
  const bottom = Math.min(height, rect.y + rect.height);
  return right > x && bottom > y
    ? { x, y, width: right - x, height: bottom - y }
    : null;
}

export function union(a: Rect | null, b: Rect | null): Rect | null {
  if (!a || !b) {
    return a ?? b;
  }
  const x = Math.min(a.x, b.x);
  const y = Math.min(a.y, b.y);
  return {
    x,
    y,
    width: Math.max(a.x + a.width, b.x + b.width) - x,
    height: Math.max(a.y + a.height, b.y + b.height) - y,
  };
}

/** The size with no side longer than the limit, in the same proportions. */
export function within(size: Size, limit: number): Size {
  const scale = Math.min(1, limit / Math.max(size.width, size.height));
  return {
    width: Math.max(1, Math.round(size.width * scale)),
    height: Math.max(1, Math.round(size.height * scale)),
  };
}

/** Where a picture lies on the screen: its left upper corner, and the size of its pixels. */
export interface View extends Point {
  scale: number;
}

const MIN_SCALE = 0.02;
const MAX_SCALE = 32;

/** The whole picture in the middle, but never larger than it is. */
export function fit(picture: Size, screen: Size, margin = 16): View {
  const scale = Math.min(
    1,
    Math.max(
      MIN_SCALE,
      Math.min(
        (screen.width - 2 * margin) / picture.width,
        (screen.height - 2 * margin) / picture.height,
      ),
    ),
  );
  return {
    scale,
    x: (screen.width - picture.width * scale) / 2,
    y: (screen.height - picture.height * scale) / 2,
  };
}

/** Changes the scale, while the point of the picture below `at` stays there. */
export function zoom(view: View, factor: number, at: Point): View {
  const scale = Math.min(MAX_SCALE, Math.max(MIN_SCALE, view.scale * factor));
  const change = scale / view.scale;
  return {
    scale,
    x: at.x - (at.x - view.x) * change,
    y: at.y - (at.y - view.y) * change,
  };
}

/** Two fingers move and zoom at once. */
export function pinch(
  view: View,
  [a, b]: [Point, Point],
  [c, d]: [Point, Point],
): View {
  const length = (p: Point, q: Point): number =>
    Math.max(1, Math.hypot(p.x - q.x, p.y - q.y));
  const before = { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
  const after = { x: (c.x + d.x) / 2, y: (c.y + d.y) / 2 };
  const moved = zoom(view, length(c, d) / length(a, b), before);
  return {
    ...moved,
    x: moved.x + after.x - before.x,
    y: moved.y + after.y - before.y,
  };
}

/** The point of the picture at a point of the screen. */
export const toPicture = (view: View, { x, y }: Point): Point => ({
  x: (x - view.x) / view.scale,
  y: (y - view.y) / view.scale,
});
