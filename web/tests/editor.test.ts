import assert from "node:assert/strict";
import { test } from "node:test";

import { adjust, UNCHANGED } from "../src/editor/adjust.ts";
import { Blur } from "../src/editor/blur.ts";
import { fromHex, readCode, toCode, toHex } from "../src/editor/colors.ts";
import {
  clip,
  fit,
  pinch,
  toPicture,
  union,
  within,
  zoom,
} from "../src/editor/geometry.ts";
import { History } from "../src/editor/history.ts";
import { arrowHead, boundsOf, straighten } from "../src/editor/shapes.ts";
import { cover, Stroke } from "../src/editor/strokes.ts";

const near = (value: number, expected: number, by = 0.01): void =>
  assert.ok(Math.abs(value - expected) <= by, `${value} is not ${expected}`);

test("a rectangle stays inside of the picture", () => {
  const size = { width: 100, height: 50 };
  const rect = { x: -5, y: 40, width: 20, height: 20 };
  assert.deepEqual(clip(rect, size), { x: 0, y: 40, width: 15, height: 10 });
  assert.equal(clip({ x: 100, y: 0, width: 5, height: 5 }, size), null);
  assert.deepEqual(
    union(
      { x: 0, y: 0, width: 2, height: 2 },
      { x: 5, y: 1, width: 1, height: 4 },
    ),
    { x: 0, y: 0, width: 6, height: 5 },
  );
  assert.equal(union(null, null), null);
});

test("large pictures become smaller", () => {
  assert.deepEqual(within({ width: 8000, height: 2000 }, 4096), {
    width: 4096,
    height: 1024,
  });
  const small = { width: 10, height: 20 };
  assert.deepEqual(within(small, 4096), small);
});

test("zooming keeps the point below the pointer", () => {
  const view = fit({ width: 1000, height: 500 }, { width: 532, height: 532 });
  assert.equal(view.scale, 0.5);
  const at = { x: 100, y: 300 };
  const before = toPicture(view, at);
  const after = toPicture(zoom(view, 3, at), at);
  near(after.x, before.x);
  near(after.y, before.y);
  // Two fingers that move apart and to the right.
  const fingers = pinch(
    { x: 0, y: 0, scale: 1 },
    [
      { x: 0, y: 0 },
      { x: 10, y: 0 },
    ],
    [
      { x: 15, y: 0 },
      { x: 35, y: 0 },
    ],
  );
  assert.deepEqual(fingers, { x: 15, y: 0, scale: 2 });
});

test("colors have an opacity", () => {
  assert.equal(toHex(fromHex("#0a80ff")), "#0a80ff");
  assert.equal(toCode("#0a80ff", 0.5), "#0a80ff80");
  assert.equal(toCode("#0a80ff", 1), "#0a80ff");
  assert.deepEqual(readCode(" F00 "), { color: "#ff0000", opacity: 1 });
  assert.deepEqual(readCode("#0a80ff80"), { color: "#0a80ff", opacity: 0.5 });
  for (const text of ["", "#12", "#12345", "red", "#1234567"]) {
    assert.equal(readCode(text), null, text);
  }
});

test("a tip has a hard or a soft edge", () => {
  const hard = { size: 10, softness: 0 };
  assert.deepEqual(
    [0, 4.4, 5.6].map((d) => cover(d, hard)),
    [1, 1, 0],
  );
  const soft = { size: 10, softness: 1 };
  const falling = [0, 1, 2, 3, 4, 5].map((d) => cover(d, soft));
  assert.equal(falling[0], 1);
  assert.ok(falling.every((v, i) => i === 0 || v < (falling[i - 1] ?? 0)));
  // One pixel is still visible.
  assert.ok(cover(0, { size: 1, softness: 0 }) >= 0.5);
});

test("a stroke is even where it crosses itself", () => {
  const size = { width: 40, height: 40 };
  const stroke = new Stroke(size, { size: 6, softness: 0.5 });
  for (const [x, y] of [
    [5, 20],
    [35, 20],
    [20, 5],
    [20, 35],
  ] as const) {
    stroke.add({ x, y });
  }
  const at = (x: number, y: number) => stroke.covered[y * 40 + x] ?? 0;
  assert.equal(Math.max(...stroke.covered), 255);
  assert.equal(at(10, 20), at(19, 20));
  assert.equal(at(0, 0), 0);
  const rect = { x: 9, y: 19, width: 2, height: 3 };
  const pixels = stroke.tint(rect, { red: 1, green: 2, blue: 3 });
  assert.deepEqual([...pixels.slice(12, 16)], [1, 2, 3, at(10, 20)]);
});

test("a stroke outside of the picture does nothing", () => {
  const stroke = new Stroke({ width: 4, height: 4 }, { size: 4, softness: 0 });
  assert.equal(stroke.add({ x: -20, y: -20 }), null);
  assert.deepEqual(stroke.add({ x: -20, y: 2 }), null);
  assert.ok(stroke.add({ x: 2, y: 2 }));
  assert.ok(Math.max(...stroke.covered) > 0);
});

test("a blur only knows averages", () => {
  const size = { width: 16, height: 16 };
  // Black and white in turn: details that must not be left.
  const read = ({ width, height }: { width: number; height: number }) =>
    Uint8ClampedArray.from({ length: width * height * 4 }, (_, i) =>
      i % 4 === 3 ? 255 : Math.floor(i / 4) % 2 ? 255 : 0,
    );
  const blur = new Blur(size, 8, read);
  for (const [x, y] of [
    [0, 0],
    [7, 8],
    [15, 15],
  ] as const) {
    const color = blur.at(x, y);
    [127.5, 127.5, 127.5, 255].forEach((v, i) => near(color[i] ?? 0, v));
  }
  // Transparent pixels do not make others darker.
  const half = new Blur(size, 8, ({ width, height }) =>
    Uint8ClampedArray.from({ length: width * height * 4 }, (_, i) =>
      Math.floor(i / 4) % 2 ? 200 : 0,
    ),
  );
  assert.deepEqual(half.at(8, 8).map(Math.round), [200, 200, 200, 100]);
});

test("shapes can be straight", () => {
  const from = { x: 10, y: 10 };
  assert.deepEqual(straighten("rectangle", from, { x: 0, y: 14 }), {
    x: 0,
    y: 20,
  });
  const to = straighten("line", from, { x: 20, y: 11 });
  near(to.y, 10);
  near(to.x, 10 + Math.hypot(10, 1));
});

test("the head of an arrow is inside of its bounds", () => {
  const arrow = {
    kind: "arrow" as const,
    from: { x: 0, y: 50 },
    to: { x: 100, y: 50 },
    width: 10,
    filled: false,
  };
  const { corners, end } = arrowHead(arrow);
  assert.deepEqual(corners[0], arrow.to);
  assert.ok(end.x > 60 && end.x < 100);
  const bounds = boundsOf(arrow);
  for (const { x, y } of corners) {
    assert.ok(x >= bounds.x && x <= bounds.x + bounds.width);
    assert.ok(y >= bounds.y && y <= bounds.y + bounds.height);
  }
  // Without a length, there is nothing to divide by.
  const point = arrowHead({ ...arrow, to: arrow.from });
  assert.ok(point.corners.every(({ x, y }) => x === 0 && y === 50));
});

test("adjusts brightness, contrast and saturation", () => {
  const change = (by: object, ...color: number[]): number[] => {
    const pixels = Uint8ClampedArray.from([...color, 90]);
    adjust(pixels, { ...UNCHANGED, ...by });
    return [...pixels];
  };
  assert.deepEqual(change({}, 10, 20, 30), [10, 20, 30, 90]);
  assert.deepEqual(change({ brightness: 2 }, 10, 20, 200), [20, 40, 255, 90]);
  assert.deepEqual(change({ contrast: 0 }, 0, 100, 255), [128, 128, 128, 90]);
  const [red, green, blue] = change({ saturation: 0 }, 255, 0, 0);
  assert.deepEqual([red, green, blue], [54, 54, 54]);
});

test("steps can be undone and done again", () => {
  let value = "c";
  const swap = (step: string): string => {
    const before = value;
    value = step;
    return before;
  };
  const history = new History<string>(10, () => 4);
  assert.equal(history.canUndo, false);
  history.undo(swap);
  assert.equal(value, "c");
  for (const step of ["x", "a", "b"]) {
    history.add(step);
  }
  history.undo(swap);
  history.undo(swap);
  // The oldest one did not fit.
  assert.deepEqual([value, history.canUndo], ["a", false]);
  history.redo(swap);
  assert.equal(value, "b");
  history.redo(swap);
  assert.deepEqual([value, history.canRedo], ["c", false]);
  history.undo(swap);
  history.add("d");
  assert.equal(history.canRedo, false);

  const large = new History<number>(1, () => 5);
  large.add(1);
  assert.equal(large.canUndo, true);
});
