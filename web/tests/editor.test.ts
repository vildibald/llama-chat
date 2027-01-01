import assert from "node:assert/strict";
import { test } from "node:test";

import { adjust, UNCHANGED } from "../src/editor/adjust.ts";
import {
  cutAround,
  distancesTo,
  markedRect,
  sizeForModel,
  soften,
  toMask,
  toPlate,
} from "../src/editor/area.ts";
import { Blur } from "../src/editor/blur.ts";
import { eraserPrompt } from "../src/editor/erase.ts";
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
import {
  boxOf,
  caretOf,
  cropLabels,
  findLabel,
  moveLabel,
  resizeLabels,
  scaleLabel,
  toBake,
  type Label,
} from "../src/editor/labels.ts";
import { PenButton, type PenEvent } from "../src/editor/pen.ts";
import { arrowHead, boundsOf, straighten } from "../src/editor/shapes.ts";
import { cover, Stroke } from "../src/editor/strokes.ts";
import { matchTone } from "../src/editor/tone.ts";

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

test("a cut-out has surroundings and stays inside of the picture", () => {
  const picture = { width: 2000, height: 1000 };
  // Large marks get half of their length on each side.
  assert.deepEqual(
    cutAround({ x: 800, y: 400, width: 400, height: 200 }, picture),
    { x: 600, y: 200, width: 800, height: 600 },
  );
  // Small ones get enough to see where they are, also at the border.
  assert.deepEqual(
    cutAround({ x: 0, y: 990, width: 10, height: 10 }, picture),
    {
      x: 0,
      y: 616,
      width: 384,
      height: 384,
    },
  );
  const tiny = { width: 200, height: 100 };
  assert.deepEqual(cutAround({ x: 5, y: 5, width: 5, height: 5 }, tiny), {
    x: 0,
    y: 0,
    ...tiny,
  });
});

test("models get sizes that they can work with", () => {
  for (const [width, height, expected] of [
    [1216, 832, [1216, 832]],
    [1536, 1536, [1536, 1536]],
    [384, 384, [1024, 1024]],
    [4096, 4096, [1536, 1536]],
    [200, 100, [1440, 736]],
    [4096, 10, [2048, 32]],
  ] as const) {
    const size = sizeForModel({ width, height });
    assert.deepEqual([size.width, size.height], expected);
  }
});

test("the result covers the mark and fades out before the cut-out ends", () => {
  const picture = { width: 600, height: 500 };
  const mark = new Uint8Array(600 * 500);
  assert.equal(markedRect(mark, picture), null);
  for (let y = 200; y < 300; y++) {
    mark.fill(255, y * 600 + 250, y * 600 + 350);
  }
  const marked = markedRect(mark, picture);
  assert.deepEqual(marked, { x: 250, y: 200, width: 100, height: 100 });
  assert.ok(marked);
  const cut = cutAround(marked, picture);
  const distances = distancesTo(mark, picture, cut);
  const cover = soften(distances, marked);
  const at = (x: number, y: number): number =>
    cover[(y - cut.y) * cut.width + x - cut.x] ?? -1;
  assert.equal(at(250, 200), 255);
  // It grows by 4 pixels and fades over 12.
  assert.equal(at(246, 250), 255);
  assert.ok(at(240, 250) > 0 && at(240, 250) < 255);
  assert.equal(at(233, 250), 0);
  assert.equal(at(cut.x, cut.y), 0);

  // What may change is transparent, and includes all that is laid back.
  const mask = toMask(cover);
  cover.forEach((value, index) =>
    assert.equal(mask[index * 4 + 3], value > 0 ? 0 : 255),
  );
  // What hides the thing from the model ends where the result begins to fade, and a mask can go
  // further than both.
  const plate = toPlate(cover, { red: 1, green: 2, blue: 3 });
  cover.forEach((value, index) =>
    assert.deepEqual(
      [...plate.slice(index * 4, index * 4 + 4)],
      value === 255 ? [1, 2, 3, 255] : [0, 0, 0, 0],
    ),
  );
  const larger = soften(distances, marked, 20);
  assert.equal(larger[(250 - cut.y) * cut.width + 226 - cut.x], 255);
});

test("a result gets the tone of its surroundings", () => {
  const size = { width: 200, height: 100 };
  const original = new Uint8ClampedArray(200 * 100 * 4).fill(255);
  const made = original.slice();
  const cover = new Uint8Array(200 * 100);
  for (let at = 0; at < cover.length; at++) {
    const [x, y] = [at % 200, Math.floor(at / 200)];
    original.set([100, 100, 100], at * 4);
    // The model made it all darker and more red, and filled the mark.
    made.set([110, 90, 90], at * 4);
    if (x >= 80 && x < 120 && y >= 30 && y < 70) {
      cover[at] = 255;
      original.set([0, 0, 255], at * 4);
      made.set([60, 90, 90], at * 4);
    }
    // Something else has changed here, which says nothing about the tone.
    if (x < 20) {
      made.set([255, 255, 255], at * 4);
    }
  }
  const before = made.slice();
  matchTone(made, original, cover, size);
  const at = (x: number, y: number): number[] => [
    ...made.slice((y * 200 + x) * 4, (y * 200 + x) * 4 + 4),
  ];
  assert.deepEqual(at(100, 50), [50, 100, 100, 255]);
  assert.deepEqual(at(80, 30), [50, 100, 100, 255]);
  assert.deepEqual(at(60, 50), [110, 90, 90, 255]);

  // Without surroundings, nothing is known.
  const alone = before.slice();
  matchTone(alone, original, cover.slice().fill(255), size);
  assert.deepEqual(alone, before);
});

test("the wish of the user comes after the prompt of the eraser", () => {
  const plain = eraserPrompt(" ");
  assert.match(plain, /^The flat magenta area is a hole .* as it is\.$/);
  assert.equal(eraserPrompt(" a brick wall "), `${plain} a brick wall`);
});

/** Every letter is half as wide as high. */
const ruler = (line: string, size: number): number => (line.length * size) / 2;
const label = (change: Partial<Label> = {}): Label => ({
  id: 1,
  x: 10,
  y: 20,
  text: "abcd\nef",
  size: 20,
  color: "#000000",
  opacity: 1,
  ...change,
});

test("a label is found where its lines are", () => {
  const box = { x: 10, y: 20, width: 40, height: 50 };
  assert.deepEqual(boxOf(label(), ruler), box);
  const labels = [label(), label({ id: 2, x: 30 })];
  const find = (x: number, y: number, reach = 0): number | undefined =>
    findLabel(labels, { x, y }, reach, ruler)?.id;
  assert.equal(find(15, 30), 1);
  // The later one lies above.
  assert.equal(find(40, 30), 2);
  assert.equal(find(5, 30), undefined);
  assert.equal(find(5, 30, 6), 1);
  const line = { width: 0, height: 25 };
  assert.deepEqual(caretOf(label(), 3, ruler), { x: 40, y: 20, ...line });
  assert.deepEqual(caretOf(label(), 6, ruler), { x: 20, y: 45, ...line });
});

test("a label moves and grows, but does not get lost", () => {
  const picture = { width: 100, height: 100 };
  const moved = moveLabel(label(), { x: 5, y: -3 }, picture, ruler);
  assert.deepEqual([moved.x, moved.y], [15, 17]);
  const right = moveLabel(label(), { x: 900, y: 900 }, picture, ruler);
  assert.deepEqual([right.x, right.y], [90, 90]);
  const left = moveLabel(label(), { x: -900, y: -900 }, picture, ruler);
  assert.deepEqual([left.x, left.y], [-30, -40]);

  const scaled = (x: number, y: number): number =>
    scaleLabel(label(), { x, y }, ruler).size;
  assert.equal(scaled(40, 50), 40);
  assert.equal(scaled(-20, -25), 10);
  assert.equal(scaled(-900, -900), 1);
  assert.equal(scaled(9000, 9000), 800);
});

test("labels follow a crop and an even resize", () => {
  const part = { x: 5, y: 10, width: 50, height: 50 };
  const far = label({ id: 2, x: 300 });
  const [kept, ...others] = cropLabels([label(), far], part, ruler);
  assert.deepEqual([kept?.x, kept?.y, others], [5, 10, []]);

  const from = { width: 201, height: 100 };
  const [half] =
    resizeLabels([label()], from, { width: 101, height: 50 }) ?? [];
  near(half?.size ?? 0, 10, 0.1);
  near(half?.y ?? 0, 10);
  assert.equal(resizeLabels([label()], from, { width: 201, height: 50 }), null);
});

test("a label takes along what lies below it", () => {
  const rect = (x: number) => ({ x, y: 0, width: 10, height: 10 });
  const rects = [rect(0), rect(5), rect(12), rect(40)];
  const baked = (at: number): number[] =>
    [...toBake(rects, (found) => found === rects[at])].sort();
  assert.deepEqual(baked(0), [0]);
  assert.deepEqual(baked(1), [0, 1]);
  assert.deepEqual(baked(2), [0, 1, 2]);
  assert.deepEqual(baked(3), [3]);
});

test("the button of a pen switches, or holds while it draws", () => {
  const pen = (button: number, buttons: number, type = "pen"): PenEvent => ({
    pointerType: type,
    pointerId: 1,
    button,
    buttons,
  });
  const button = new PenButton();
  const hover = (buttons: number): boolean => button.move(pen(-1, buttons));
  const stroke = (held = 0, all = 1): boolean => {
    const takesAway = button.down(pen(held, all));
    // While it touches, its tip counts as a button.
    assert.equal(button.move(pen(-1, all)), false);
    button.up(pen(held, 0));
    return takesAway;
  };
  assert.equal(hover(0), false);
  assert.equal(stroke(), false);

  // A press above the screen switches once, and letting go changes nothing.
  assert.equal(hover(1), true);
  assert.equal(hover(1), false);
  assert.equal(hover(0), false);
  assert.equal(stroke(), false);
  assert.equal(hover(1), true);
  assert.equal(hover(0), false);

  // Held while it draws, it switches back at the end, and not between strokes.
  assert.equal(hover(1), true);
  assert.equal(stroke(), false);
  assert.equal(hover(1), false);
  assert.equal(stroke(), false);
  assert.equal(hover(0), true);
  assert.equal(hover(0), false);

  // Windows and others: the touch has the button, or the eraser at the other end.
  assert.equal(stroke(2, 2), true);
  assert.equal(stroke(0, 3), true);
  assert.equal(stroke(5, 32), true);
  assert.equal(stroke(), false);

  // Fingers and the right button of a mouse are something else.
  assert.equal(button.move(pen(-1, 1, "mouse")), false);
  assert.equal(button.down(pen(2, 2, "mouse")), false);
  assert.equal(button.down(pen(0, 1, "touch")), false);
});
