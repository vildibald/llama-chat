/** What counts of a `PointerEvent`. */
export type PenEvent = Pick<
  PointerEvent,
  "pointerType" | "button" | "buttons" | "pointerId"
>;

/** The button at the side of a pen, and the eraser at its other end. */
const SIDE = { button: 2, buttons: 2 };
const END = { button: 5, buttons: 32 };

/**
 * Whether the button of a pen is held. Browsers on Android say it only while the pen is above the
 * screen: as soon as it touches, they report the same as without the button. So this remembers it.
 */
export class PenButton {
  #touching = new Set<number>();
  #isHeld = false;

  /** A pen that moves. Tells whether its button is held. */
  move(event: PenEvent): boolean {
    if (event.pointerType === "pen" && !this.#touching.has(event.pointerId)) {
      // Nothing touches, so any button is one of the pen.
      this.#isHeld = event.buttons !== 0;
    }
    return this.#isHeld;
  }

  /** A pen that touches. Tells whether its button is held. */
  down(event: PenEvent): boolean {
    if (event.pointerType !== "pen") {
      return false;
    }
    this.#touching.add(event.pointerId);
    this.#isHeld ||= [SIDE, END].some(
      ({ button, buttons }) =>
        event.button === button || (event.buttons & buttons) !== 0,
    );
    return this.#isHeld;
  }

  /** The pen has left. It tells again about its button when it comes back. */
  up(event: PenEvent): void {
    if (this.#touching.delete(event.pointerId)) {
      this.#isHeld = false;
    }
  }
}
