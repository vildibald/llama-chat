/**
 * Steps that can be undone. A step holds what to put back, and putting it back gives the step that
 * brings the change again.
 */
export class History<Step> {
  #undo: Step[] = [];
  #redo: Step[] = [];
  readonly #limit: number;
  readonly #bytes: (step: Step) => number;

  /** With more than `limit` bytes, the oldest steps are forgotten. */
  constructor(limit: number, bytes: (step: Step) => number) {
    this.#limit = limit;
    this.#bytes = bytes;
  }

  get canUndo(): boolean {
    return this.#undo.length > 0;
  }

  get canRedo(): boolean {
    return this.#redo.length > 0;
  }

  add(step: Step): void {
    this.#redo = [];
    this.#undo.push(step);
    let total = this.#undo.reduce((sum, step) => sum + this.#bytes(step), 0);
    // The last one always can be undone.
    while (total > this.#limit && this.#undo.length > 1) {
      const oldest = this.#undo.shift();
      total -= oldest === undefined ? 0 : this.#bytes(oldest);
    }
  }

  undo(swap: (step: Step) => Step): void {
    const step = this.#undo.pop();
    if (step !== undefined) {
      this.#redo.push(swap(step));
    }
  }

  redo(swap: (step: Step) => Step): void {
    const step = this.#redo.pop();
    if (step !== undefined) {
      this.#undo.push(swap(step));
    }
  }

  clear(): void {
    this.#undo = [];
    this.#redo = [];
  }
}
