/** What counts of a `PointerEvent`. */
export type PenEvent = Pick<
  PointerEvent,
  "pointerType" | "button" | "buttons" | "pointerId"
>;

/** The button at the side of a pen, and the eraser at its other end. */
const SIDE = { button: 2, buttons: 2 };
const END = { button: 5, buttons: 32 };

/**
 * The button of a pen. On Android, only a pen above the screen tells about it. A Samsung pen that
 * touches with its button held tells nothing at all in some browsers, and looks as if without the
 * button in others. So a press above the screen switches the mode. If the pen then draws while the
 * button is held, letting go switches back.
 */
export class PenButton {
  #touching = new Set<number>();
  #isHeld = false;
  #hasDrawn = false;

  /** Tells whether the mode switches now. */
  move(event: PenEvent): boolean {
    if (event.pointerType !== "pen" || this.#touching.has(event.pointerId)) {
      return false;
    }
    // Nothing touches, so any button is the one of the pen.
    const isHeld = event.buttons !== 0;
    if (isHeld === this.#isHeld) {
      return false;
    }
    this.#isHeld = isHeld;
    const switches = isHeld || this.#hasDrawn;
    this.#hasDrawn = false;
    return switches;
  }

  /** Tells whether this stroke takes away in any mode: with a button that the touch itself has. */
  down(event: PenEvent): boolean {
    if (event.pointerType !== "pen") {
      return false;
    }
    this.#touching.add(event.pointerId);
    if (this.#isHeld) {
      this.#hasDrawn = true;
      return false;
    }
    return [SIDE, END].some(
      ({ button, buttons }) =>
        event.button === button || (event.buttons & buttons) !== 0,
    );
  }

  up(event: PenEvent): void {
    this.#touching.delete(event.pointerId);
  }
}
