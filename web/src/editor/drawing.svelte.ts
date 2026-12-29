import { toFilter, UNCHANGED, type Adjustment } from "./adjust.ts";
import { Blur } from "./blur.ts";
import type { Board } from "./board.ts";
import { fromHex } from "./colors.ts";
import {
  around,
  clip,
  union,
  type Point,
  type Rect,
  type Size,
} from "./geometry.ts";
import { markedRect } from "./area.ts";
import { Mark } from "./mark.ts";
import {
  arrowHead,
  boundsOf,
  straighten,
  type Shape,
  type ShapeKind,
} from "./shapes.ts";
import { Stroke } from "./strokes.ts";

export type Tool =
  | "move"
  | "mark"
  | "brush"
  | "eraser"
  | "blur"
  | "picker"
  | ShapeKind
  | "text"
  | "crop"
  | "resize"
  | "adjust";

const SHAPES: Tool[] = ["line", "arrow", "rectangle", "ellipse"];
export const isShape = (tool: Tool): tool is ShapeKind => SHAPES.includes(tool);
/** What is drawn with a round tip. */
export const hasTip = (tool: Tool): boolean =>
  ["mark", "brush", "eraser", "blur"].includes(tool);

export const MAX_TIP = 600;
const LINE_HEIGHT = 1.25;

/** What the user has chosen for the tools. It stays for the next picture. */
export class Options {
  tool = $state<Tool>("brush");
  color = $state("#e02020");
  opacity = $state(1);
  /** Of the eraser. Otherwise it would erase only a part after painting with a light color. */
  erasing = $state(1);
  /** The diameter of brush, eraser and blur. */
  size = $state(24);
  /** The diameter for marking. */
  marking = $state(64);
  /** Marking takes away. */
  removes = $state(false);
  softness = $state(0.2);
  /** How coarse the blur is, in pixels of the picture. */
  strength = $state(24);
  line = $state(6);
  filled = $state(false);
  text = $state("");
  textSize = $state(64);

  /** The size of the round tip. */
  get tip(): number {
    return this.tool === "mark" ? this.marking : this.size;
  }

  set tip(value: number) {
    if (this.tool === "mark") {
      this.marking = value;
    } else {
      this.size = value;
    }
  }
}

/** What the pointer is doing. */
type Action =
  | { kind: "stroke"; stroke: Stroke; blur: Blur | null; rect: Rect | null }
  | { kind: "mark"; mark: Mark; stroke: Stroke }
  | { kind: "shape"; from: Point; rect: Rect | null }
  | { kind: "text"; from: Point; before: Point }
  | { kind: "pick" }
  | { kind: "crop"; anchor: Point }
  | { kind: "crop-move"; from: Point; before: Rect };

/** One picture that is being edited. */
export class Drawing {
  readonly board: Board;
  readonly options: Options;
  size = $state.raw<Size>({ width: 1, height: 1 });
  canUndo = $state(false);
  canRedo = $state(false);
  /** Since it was opened or saved. */
  changed = $state(false);
  crop = $state.raw<Rect | null>(null);
  adjustment = $state<Adjustment>({ ...UNCHANGED });
  /** The left upper corner of the text that is not placed yet. */
  textAt = $state.raw<Point | null>(null);
  /** What the text touches. */
  textRect = $state.raw<Rect | null>(null);

  /** What a model may change. */
  mark = $state.raw<Mark | null>(null);
  /** The rectangle around the mark. Null if nothing is marked. */
  marked = $state.raw<Rect | null>(null);

  #action: Action | null = null;

  constructor(board: Board, options: Options) {
    this.board = board;
    this.options = options;
    this.size = board.size;
    if (options.tool === "crop") {
      this.crop = board.all;
    }
  }

  get filter(): string {
    return this.options.tool === "adjust" ? toFilter(this.adjustment) : "none";
  }

  /** What is not applied yet is gone. */
  choose(tool: Tool): void {
    this.cancel();
    this.discard();
    this.options.tool = tool;
    this.crop = tool === "crop" ? this.board.all : null;
  }

  /** Forgets a text, a crop and an adjustment that are not applied. */
  discard(): void {
    this.adjustment = { ...UNCHANGED };
    if (this.textAt) {
      this.textAt = null;
      this.textRect = null;
      this.board.clear();
      this.board.show(this.board.all);
    }
    if (this.crop) {
      this.crop = this.board.all;
    }
  }

  /** `reach` is how far from a corner still counts, in pixels of the picture. */
  down(point: Point, reach: number): void {
    const { tool, size, softness, strength, text } = this.options;
    if (tool === "mark") {
      this.mark ??= new Mark(this.size);
      const tip = { size: this.options.marking, softness: 0 };
      const stroke = new Stroke(this.size, tip);
      this.#action = { kind: "mark", mark: this.mark, stroke };
      this.#drawMark([point]);
    } else if (hasTip(tool)) {
      const { board } = this;
      this.#action = {
        kind: "stroke",
        stroke: new Stroke(board.size, { size, softness }),
        blur:
          tool === "blur"
            ? new Blur(board.size, strength, (rect) => board.read(rect))
            : null,
        rect: null,
      };
      this.#draw([point]);
    } else if (isShape(tool)) {
      this.#action = { kind: "shape", from: point, rect: null };
    } else if (tool === "picker") {
      this.#action = { kind: "pick" };
      this.#pick(point);
    } else if (tool === "text" && text.trim()) {
      const isOn = this.textRect !== null && contains(this.textRect, point);
      if (!isOn) {
        this.textAt = point;
        this.showText();
      }
      const before = this.textAt ?? point;
      this.#action = { kind: "text", from: point, before };
    } else if (tool === "crop") {
      this.#action = this.#beginCrop(point, reach);
    }
  }

  /** `straight` makes squares, circles and straight lines. */
  move(points: Point[], straight: boolean): void {
    const action = this.#action;
    const to = points.at(-1);
    if (!action || !to) {
      return;
    }
    if (action.kind === "stroke") {
      this.#draw(points);
    } else if (action.kind === "mark") {
      this.#drawMark(points);
    } else if (action.kind === "shape") {
      this.#drawShape(action, to, straight);
    } else if (action.kind === "pick") {
      this.#pick(to);
    } else if (action.kind === "text") {
      const { from, before } = action;
      this.textAt = {
        x: before.x + to.x - from.x,
        y: before.y + to.y - from.y,
      };
      this.showText();
    } else if (action.kind === "crop") {
      const end = straight ? straighten("rectangle", action.anchor, to) : to;
      const rect = clip(around([action.anchor, end]), this.size);
      this.crop = rect ?? this.crop;
    } else {
      const { from, before } = action;
      const limit = (value: number, most: number): number =>
        Math.min(most, Math.max(0, Math.round(value)));
      this.crop = {
        ...before,
        x: limit(before.x + to.x - from.x, this.size.width - before.width),
        y: limit(before.y + to.y - from.y, this.size.height - before.height),
      };
    }
  }

  up(): void {
    const action = this.#action;
    this.#action = null;
    if (action?.kind === "stroke" || action?.kind === "shape") {
      if (action.rect) {
        const erases = this.options.tool === "eraser";
        this.board.apply(action.rect, this.#opacity, erases);
        this.#noteChange();
      }
    } else if (action?.kind === "mark") {
      action.mark.add(action.stroke, this.options.removes);
      this.marked = markedRect(action.mark.covered, this.size);
    }
  }

  /** Forgets what the pointer has begun, such as when a second finger comes. */
  cancel(): void {
    const action = this.#action;
    this.#action = null;
    if (action?.kind === "stroke" || action?.kind === "shape") {
      this.board.clear();
      this.board.show(this.board.all);
    } else if (action?.kind === "mark") {
      action.mark.show(this.board.all, null, false);
    }
  }

  clearMark(): void {
    this.mark = null;
    this.marked = null;
  }

  #drawMark(points: Point[]): void {
    const action = this.#action;
    if (action?.kind === "mark") {
      const { mark, stroke } = action;
      for (const point of points) {
        const rect = stroke.add(point);
        if (rect) {
          mark.show(rect, stroke, this.options.removes);
        }
      }
    }
  }

  /** Lays something over a part of the picture, or replaces all of it. */
  place(source: HTMLCanvasElement, rect: Rect | null): void {
    if (!rect) {
      this.#redraw(source, (picture) => picture.drawImage(source, 0, 0));
      return;
    }
    this.cancel();
    this.discard();
    this.board.draw((layer) => layer.drawImage(source, rect.x, rect.y));
    this.board.apply(rect);
    this.#noteChange();
  }

  get #opacity(): number {
    const { tool, opacity, erasing } = this.options;
    return tool === "blur" ? 1 : tool === "eraser" ? erasing : opacity;
  }

  #draw(points: Point[]): void {
    const action = this.#action;
    if (action?.kind !== "stroke") {
      return;
    }
    const { stroke, blur } = action;
    let fresh: Rect | null = null;
    for (const point of points) {
      fresh = union(fresh, stroke.add(point));
    }
    if (!fresh) {
      return;
    }
    const rect = fresh;
    const pixels = stroke.tint(rect, fromHex(this.options.color));
    if (blur) {
      stroke.each(rect, (at, to) => {
        const covered = stroke.covered[at] ?? 0;
        if (covered > 0) {
          const place = to / 4;
          const x = rect.x + (place % rect.width);
          const y = rect.y + Math.floor(place / rect.width);
          const [red, green, blue, alpha] = blur.at(x, y);
          pixels[to] = red;
          pixels[to + 1] = green;
          pixels[to + 2] = blue;
          pixels[to + 3] = (covered * alpha) / 255;
        }
      });
    }
    this.board.put(rect, pixels);
    this.board.show(rect, this.#opacity, this.options.tool === "eraser");
    action.rect = union(action.rect, rect);
  }

  #drawShape(
    action: Extract<Action, { kind: "shape" }>,
    to: Point,
    straight: boolean,
  ): void {
    const { tool, color, line, filled, opacity } = this.options;
    if (!isShape(tool)) {
      return;
    }
    const { from } = action;
    const shape: Shape = {
      kind: tool,
      from,
      to: straight ? straighten(tool, from, to) : to,
      width: line,
      filled,
    };
    this.board.draw((layer) => paint(layer, shape, color));
    const rect = boundsOf(shape);
    // Also where the shape was before.
    const touched = union(action.rect, rect);
    if (touched) {
      this.board.show(touched, opacity);
    }
    action.rect = rect;
  }

  /** Shows the text that is not placed yet, after it or its look has changed. */
  showText(): void {
    const { text, textSize, color, opacity } = this.options;
    const at = this.textAt;
    if (!at) {
      return;
    }
    let width = 0;
    const lines = text.split("\n");
    this.board.draw((layer) => {
      layer.font = `600 ${textSize}px system-ui, sans-serif`;
      layer.textBaseline = "top";
      layer.fillStyle = color;
      lines.forEach((line, index) => {
        layer.fillText(line, at.x, at.y + index * textSize * LINE_HEIGHT);
        width = Math.max(width, layer.measureText(line).width);
      });
    });
    const height = lines.length * textSize * LINE_HEIGHT;
    const corners = [at, { x: at.x + width, y: at.y + height }];
    // Letters can be larger than their line.
    this.textRect = around(corners, textSize / 3);
    this.board.show(this.board.all, opacity);
  }

  placeText(): void {
    const { textRect } = this;
    if (textRect && this.options.text.trim()) {
      this.board.apply(textRect, this.options.opacity);
      this.#noteChange();
    }
    this.textAt = null;
    this.textRect = null;
    this.board.clear();
    this.board.show(this.board.all);
  }

  #pick(point: Point): void {
    const picked = this.board.colorAt(point);
    // What is fully transparent has no color.
    if (picked && picked.opacity > 0) {
      this.options.color = picked.color;
      this.options.opacity = picked.opacity;
    }
  }

  #beginCrop(point: Point, reach: number): Action {
    const rect = this.crop ?? this.board.all;
    const [right, bottom] = [rect.x + rect.width, rect.y + rect.height];
    const near = (x: number, y: number): boolean =>
      Math.abs(point.x - x) <= reach && Math.abs(point.y - y) <= reach;
    for (const [x, y, otherX, otherY] of [
      [rect.x, rect.y, right, bottom],
      [right, rect.y, rect.x, bottom],
      [rect.x, bottom, right, rect.y],
      [right, bottom, rect.x, rect.y],
    ] as const) {
      if (near(x, y)) {
        return { kind: "crop", anchor: { x: otherX, y: otherY } };
      }
    }
    const isAll =
      rect.width === this.size.width && rect.height === this.size.height;
    return !isAll && contains(rect, point)
      ? { kind: "crop-move", from: point, before: rect }
      : { kind: "crop", anchor: point };
  }

  applyCrop(): void {
    const { crop } = this;
    if (crop) {
      const { x, y, width, height } = crop;
      this.#redraw({ width, height }, (picture, before) =>
        picture.drawImage(before, -x, -y),
      );
    }
  }

  resize(size: Size): void {
    this.#redraw(size, (picture, before) =>
      picture.drawImage(before, 0, 0, size.width, size.height),
    );
  }

  /** To the right. */
  rotate(): void {
    const { width, height } = this.size;
    this.#redraw({ width: height, height: width }, (picture, before) => {
      picture.translate(height, 0);
      picture.rotate(Math.PI / 2);
      picture.drawImage(before, 0, 0);
    });
  }

  flip(direction: "across" | "down"): void {
    const { width, height } = this.size;
    this.#redraw({ width, height }, (picture, before) => {
      if (direction === "across") {
        picture.translate(width, 0);
        picture.scale(-1, 1);
      } else {
        picture.translate(0, height);
        picture.scale(1, -1);
      }
      picture.drawImage(before, 0, 0);
    });
  }

  applyAdjustment(): void {
    const { brightness, contrast, saturation } = this.adjustment;
    if (brightness !== 1 || contrast !== 1 || saturation !== 1) {
      this.board.adjust({ brightness, contrast, saturation });
      this.#noteChange();
    }
    this.adjustment = { ...UNCHANGED };
  }

  /** Applies what the user already sees in the picture, before it is saved or sent. */
  finish(): void {
    this.cancel();
    if (this.textAt) {
      this.placeText();
    }
    this.applyAdjustment();
  }

  undo(): void {
    this.#travel(() => this.board.undo());
  }

  redo(): void {
    this.#travel(() => this.board.redo());
  }

  #travel(step: () => void): void {
    this.cancel();
    this.discard();
    step();
    this.#noteChange();
  }

  #redraw(...to: Parameters<Board["redraw"]>): void {
    this.cancel();
    this.discard();
    this.board.redraw(...to);
    this.#noteChange();
  }

  #noteChange(): void {
    const { size, history } = this.board;
    const isSame =
      size.width === this.size.width && size.height === this.size.height;
    if (!isSame) {
      this.size = size;
      this.crop = this.crop && this.board.all;
      this.clearMark();
    }
    this.canUndo = history.canUndo;
    this.canRedo = history.canRedo;
    this.changed = true;
  }
}

const contains = (rect: Rect, { x, y }: Point): boolean =>
  x >= rect.x &&
  y >= rect.y &&
  x <= rect.x + rect.width &&
  y <= rect.y + rect.height;

function paint(
  layer: CanvasRenderingContext2D,
  shape: Shape,
  color: string,
): void {
  const { kind, from, to, width, filled } = shape;
  layer.strokeStyle = color;
  layer.fillStyle = color;
  layer.lineWidth = width;
  layer.lineCap = "round";
  layer.lineJoin = "round";
  layer.beginPath();
  if (kind === "rectangle") {
    layer.rect(from.x, from.y, to.x - from.x, to.y - from.y);
  } else if (kind === "ellipse") {
    const [x, y] = [(from.x + to.x) / 2, (from.y + to.y) / 2];
    const [a, b] = [Math.abs(to.x - from.x) / 2, Math.abs(to.y - from.y) / 2];
    layer.ellipse(x, y, a, b, 0, 0, 2 * Math.PI);
  } else {
    const end = kind === "arrow" ? arrowHead(shape).end : to;
    layer.moveTo(from.x, from.y);
    layer.lineTo(end.x, end.y);
  }
  if (filled && (kind === "rectangle" || kind === "ellipse")) {
    layer.fill();
  } else {
    layer.stroke();
  }
  if (kind === "arrow") {
    layer.beginPath();
    for (const { x, y } of arrowHead(shape).corners) {
      layer.lineTo(x, y);
    }
    layer.closePath();
    layer.fill();
  }
}
