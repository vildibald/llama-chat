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
import {
  boxOf,
  cropLabels,
  findLabel,
  LINE_HEIGHT,
  moveLabel,
  resizeLabels,
  scaleLabel,
  type Label,
} from "./labels.ts";
import { HOLE } from "./erase.ts";
import { Mark, PURPLE } from "./mark.ts";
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
  | "erase"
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
/** Whether a tool marks something for a model. */
export const isMarking = (tool: Tool): boolean =>
  tool === "mark" || tool === "erase";

/** What is drawn with a round tip. */
export const hasTip = (tool: Tool): boolean =>
  isMarking(tool) || ["brush", "eraser", "blur"].includes(tool);

export const MAX_TIP = 600;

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
  /** Of letters. */
  textSize = $state(64);

  /** The size of the round tip. */
  get tip(): number {
    return isMarking(this.tool) ? this.marking : this.size;
  }

  set tip(value: number) {
    if (isMarking(this.tool)) {
      this.marking = value;
    } else {
      this.size = value;
    }
  }
}

/** What the pointer is doing. */
type Action =
  | { kind: "stroke"; stroke: Stroke; blur: Blur | null; rect: Rect | null }
  | { kind: "mark"; mark: Mark; stroke: Stroke; removes: boolean }
  | { kind: "shape"; from: Point; rect: Rect | null }
  | { kind: "write"; at: Point }
  | {
      kind: "move-label" | "scale-label";
      from: Point;
      /** How it was, and what the others were. */
      label: Label;
      before: readonly Label[];
      /** A click opens the text if the label was selected before it. */
      wasSelected: boolean;
      /** How far the pointer has to go until it is more than a click. */
      slack: number;
      moved: boolean;
    }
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
  /** The label that is being typed, as it is by now. */
  typing = $state.raw<Label | null>(null);

  /** What a model may change. */
  mark = $state.raw<Mark | null>(null);
  /** The rectangle around the mark. Null if nothing is marked. */
  marked = $state.raw<Rect | null>(null);

  #labels = $state.raw<readonly Label[]>([]);
  #selected = $state<number | null>(null);
  /** The label that is being typed, as it was. Null if it is new. */
  #typed = $state.raw<Label | null>(null);
  /** The labels before a change that is not a step yet. */
  #pending: readonly Label[] | null = null;
  #nextId = 1;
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

  /** The label that the panel changes. */
  get selected(): Label | null {
    return this.#labels.find(({ id }) => id === this.#selected) ?? null;
  }

  /** Whether typing has changed something. It is no step until it ends. */
  get hasTyped(): boolean {
    return (
      this.typing !== null && this.typing.text !== (this.#typed?.text ?? "")
    );
  }

  /** In the color of the tool: the same mark is for changing and for erasing. */
  #paintMark(): void {
    const { mark } = this;
    const color = this.options.tool === "erase" ? HOLE : PURPLE;
    if (mark && mark.color !== color && isMarking(this.options.tool)) {
      mark.color = color;
      mark.show(this.board.all, null, false);
    }
  }

  /** What is not applied yet is gone, but not a text. */
  choose(tool: Tool): void {
    this.#conclude();
    this.discard();
    this.#selected = null;
    this.options.tool = tool;
    this.crop = tool === "crop" ? this.board.all : null;
    this.#paintMark();
  }

  /** Forgets a crop and an adjustment that are not applied. */
  discard(): void {
    this.adjustment = { ...UNCHANGED };
    if (this.crop) {
      this.crop = this.board.all;
    }
  }

  /**
   * `reach` is how far from a corner still counts, in pixels of the picture. `removes` makes this one
   * stroke take away from the mark.
   */
  down(point: Point, reach: number, removes = false): void {
    const { tool, size, softness, strength } = this.options;
    if (isMarking(tool)) {
      this.mark ??= new Mark(this.size);
      this.#paintMark();
      const tip = { size: this.options.marking, softness: 0 };
      const stroke = new Stroke(this.size, tip);
      this.#action = {
        kind: "mark",
        mark: this.mark,
        stroke,
        removes: removes || this.options.removes,
      };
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
    } else if (tool === "text") {
      this.#action = this.#beginText(point, reach);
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
    } else if (action.kind === "write") {
      action.at = to;
    } else if (action.kind === "move-label" || action.kind === "scale-label") {
      this.#dragLabel(action, to);
    } else if (action.kind === "crop") {
      const end = straight ? straighten("rectangle", action.anchor, to) : to;
      const rect = clip(around([action.anchor, end]), this.size);
      this.crop = rect ?? this.crop;
    } else if (action.kind === "crop-move") {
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
      action.mark.add(action.stroke, action.removes);
      this.marked = markedRect(action.mark.covered, this.size);
    } else if (action?.kind === "write") {
      this.#write(action.at);
    } else if (
      action?.kind === "move-label" ||
      action?.kind === "scale-label"
    ) {
      if (action.moved) {
        this.#pending = action.before;
        this.settle();
      } else if (action.wasSelected) {
        this.type();
      }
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
    } else if (
      action?.kind === "move-label" ||
      action?.kind === "scale-label"
    ) {
      this.#setLabels(action.before);
      this.#takeLook();
    }
  }

  clearMark(): void {
    this.mark = null;
    this.marked = null;
  }

  #drawMark(points: Point[]): void {
    const action = this.#action;
    if (action?.kind === "mark") {
      const { mark, stroke, removes } = action;
      for (const point of points) {
        const rect = stroke.add(point);
        if (rect) {
          mark.show(rect, stroke, removes);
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
    this.#conclude();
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

  /** What a click with the tool for text would catch. */
  labelAt(point: Point, reach: number): "corner" | "label" | null {
    const { selected } = this;
    if (selected) {
      const { x, y, width, height } = boxOf(selected);
      const [dx, dy] = [point.x - x - width, point.y - y - height];
      if (Math.abs(dx) <= reach && Math.abs(dy) <= reach) {
        return "corner";
      }
    }
    return findLabel(this.#labels, point, reach / 3) ? "label" : null;
  }

  #beginText(point: Point, reach: number): Action | null {
    const wasTyping = this.typing !== null;
    this.settle();
    const caught = this.labelAt(point, reach);
    const label =
      caught === "corner"
        ? this.selected
        : findLabel(this.#labels, point, reach / 3);
    if (label) {
      const wasSelected = label.id === this.#selected;
      this.#select(label.id);
      return {
        kind: caught === "corner" ? "scale-label" : "move-label",
        from: point,
        label,
        before: this.#labels,
        wasSelected,
        slack: reach / 3,
        moved: false,
      };
    }
    // This click only ends the typing.
    if (wasTyping) {
      return null;
    }
    this.#selected = null;
    return contains(this.board.all, point)
      ? { kind: "write", at: point }
      : null;
  }

  #dragLabel(
    action: Extract<Action, { kind: "move-label" | "scale-label" }>,
    to: Point,
  ): void {
    const { kind, from, label, before, slack } = action;
    const by = { x: to.x - from.x, y: to.y - from.y };
    action.moved ||= Math.hypot(by.x, by.y) > slack;
    if (action.moved) {
      const changed =
        kind === "move-label"
          ? moveLabel(label, by, this.size)
          : scaleLabel(label, by);
      this.#setLabels(replace(before, changed));
      this.#takeLook();
    }
  }

  /** Begins a new label, with the cursor where the click was. */
  #write({ x, y }: Point): void {
    const { textSize: size, color, opacity } = this.options;
    const top = y - (size * LINE_HEIGHT) / 2;
    const id = this.#nextId++;
    this.#typed = null;
    this.typing = { id, x, y: top, text: "", size, color, opacity };
  }

  /** Opens the selected label for typing. */
  type(): void {
    this.settle();
    const { selected } = this;
    if (selected) {
      this.#typed = selected;
      this.typing = selected;
      this.board.setLabels(this.#labels, selected.id);
    }
  }

  setText(text: string): void {
    this.typing &&= { ...this.typing, text };
  }

  /** Gives the selected label the look that was chosen. `finishLook` makes a step of it. */
  setLook(): void {
    const { textSize: size, color, opacity } = this.options;
    if (this.typing) {
      this.typing = { ...this.typing, size, color, opacity };
      return;
    }
    const { selected } = this;
    // A resized picture can have letters with a part of a pixel, which the panel does not show.
    if (
      selected &&
      (Math.round(selected.size) !== size ||
        selected.color !== color ||
        selected.opacity !== opacity)
    ) {
      this.#pending ??= this.#labels;
      const changed = { ...selected, size, color, opacity };
      this.#setLabels(replace(this.#labels, changed));
    }
  }

  /** Makes a step of the new look. Typing goes on. */
  finishLook(): void {
    if (!this.typing) {
      this.settle();
    }
  }

  removeLabel(): void {
    const id = this.typing?.id ?? this.#selected;
    this.#endTyping(false);
    this.settle();
    if (this.#labels.some((label) => label.id === id)) {
      this.#pending = this.#labels;
      this.#setLabels(this.#labels.filter((label) => label.id !== id));
      this.settle();
    }
  }

  deselect(): void {
    this.settle();
    this.#selected = null;
  }

  /** Ends typing, and makes a step of what has changed on the labels. */
  settle(): void {
    this.#endTyping(true);
    if (this.#pending) {
      this.board.rememberLabels(this.#pending);
      this.#pending = null;
      this.#noteChange();
    }
  }

  /** The same before something else happens to the picture. */
  #conclude(): void {
    this.cancel();
    this.settle();
  }

  #endTyping(keeps: boolean): void {
    const { typing } = this;
    if (!typing) {
      return;
    }
    const before = this.#typed;
    this.typing = null;
    this.#typed = null;
    // An empty label would be invisible.
    const isEmpty = typing.text.trim() === "";
    const isSame =
      before !== null &&
      before.text === typing.text &&
      before.size === typing.size &&
      before.color === typing.color &&
      before.opacity === typing.opacity;
    if (!keeps || isSame || (isEmpty && !before)) {
      this.#setLabels(this.#labels);
      return;
    }
    this.#pending ??= this.#labels;
    this.#setLabels(
      isEmpty
        ? this.#labels.filter(({ id }) => id !== typing.id)
        : before
          ? replace(this.#labels, typing)
          : [...this.#labels, typing],
    );
    this.#selected = isEmpty ? null : typing.id;
  }

  #select(id: number): void {
    this.#selected = id;
    this.#takeLook();
  }

  /** The panel shows the look of the selected label. */
  #takeLook(): void {
    const { selected, options } = this;
    if (selected) {
      options.textSize = Math.max(1, Math.round(selected.size));
      options.color = selected.color;
      options.opacity = selected.opacity;
    }
  }

  #setLabels(labels: readonly Label[]): void {
    this.board.setLabels(labels);
    this.#labels = labels;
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
      this.#redraw(
        { width, height },
        (picture, before) => picture.drawImage(before, -x, -y),
        cropLabels(this.#labels, crop),
      );
    }
  }

  resize(size: Size): void {
    this.#redraw(
      size,
      (picture, before) =>
        picture.drawImage(before, 0, 0, size.width, size.height),
      resizeLabels(this.#labels, this.size, size),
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
    this.#conclude();
    this.applyAdjustment();
  }

  undo(): void {
    this.#travel(() => this.board.undo());
  }

  redo(): void {
    this.#travel(() => this.board.redo());
  }

  #travel(step: () => void): void {
    this.#conclude();
    this.discard();
    step();
    this.#noteChange();
    this.#takeLook();
  }

  #redraw(...to: Parameters<Board["redraw"]>): void {
    this.#conclude();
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
    this.#labels = this.board.labels;
    this.canUndo = history.canUndo;
    this.canRedo = history.canRedo;
    this.changed = true;
  }
}

const replace = (labels: readonly Label[], changed: Label): Label[] =>
  labels.map((label) => (label.id === changed.id ? changed : label));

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
