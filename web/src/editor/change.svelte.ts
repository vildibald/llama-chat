import * as api from "../api";
import type { Chats } from "../chats.svelte";
import { editorModels, type Ability } from "../models";
import {
  cutAround,
  distancesTo,
  sizeForModel,
  soften,
  toMask,
  toPlate,
} from "./area";
import { encode } from "./encode";
import type { Drawing } from "./drawing.svelte";
import { eraserPrompt, HOLE } from "./erase";
import { within, type Rect, type Size } from "./geometry";
import { matchTone } from "./tone";

/** More would be too much memory for a phone, and for a request. */
export const MAX_SIDE = 4096;
/** What upscalers get. They make it four times as large, often more than the editor takes. */
const MAX_UPSCALED_SIDE = 2048;
/**
 * How much further than the hole a mask goes, in pixels of the model. Engines keep what is outside
 * of a mask in blocks, which would keep the color of the hole at its edge.
 */
const BEYOND_HOLE = 32;
const LAST_MODELS = "llama-chat-editor";

/** What a model has made. The user has not yet decided about it. */
export interface Result {
  canvas: HTMLCanvasElement;
  /** The part of the picture that it covers. */
  rect: Rect;
  /** It takes the place of the whole picture, maybe in another size. */
  replaces: boolean;
}

export type Purpose = "edit" | "erase" | "make";
/** What works on a picture that is there. */
export type Work = Exclude<Purpose, "make">;
const NEEDED = {
  edit: "edit_image",
  erase: "edit_image",
  make: "make_image",
} as const;

/** The work of models on pictures of the editor. */
export class Change {
  /** What the user has typed for each of them. */
  prompts = $state<Record<Work, string>>({ edit: "", erase: "" });
  working = $state(false);
  problem = $state("");
  result = $state.raw<Result | null>(null);
  /** Where the comparison goes from before to after, from 0 to 1. */
  split = $state(0);

  readonly #chats: Chats;
  #chosen = $state<Partial<Record<Purpose, string>>>(
    JSON.parse(localStorage.getItem(LAST_MODELS) ?? "{}"),
  );
  #controller: AbortController | null = null;

  constructor(chats: Chats) {
    this.#chats = chats;
  }

  /** Whether the picture has to stay as it is. */
  get blocks(): boolean {
    return this.working || this.result !== null;
  }

  models(purpose: Purpose): string[] {
    const erases = purpose === "erase";
    return editorModels(this.#chats.models, NEEDED[purpose], erases);
  }

  /** The chosen model. Empty if there is none. */
  model(purpose: Purpose): string {
    const models = this.models(purpose);
    const chosen = this.#chosen[purpose];
    return chosen && models.includes(chosen) ? chosen : (models[0] ?? "");
  }

  choose(purpose: Purpose, model: string): void {
    this.#chosen[purpose] = model;
    localStorage.setItem(LAST_MODELS, JSON.stringify(this.#chosen));
  }

  #can(work: Work, ability: Ability): boolean {
    const model = this.model(work);
    const found = this.#chats.models.find(({ id }) => id === model);
    return found?.can.includes(ability) ?? false;
  }

  /** What the model would work on, or what is missing. */
  hint(drawing: Drawing, work: Work): { ready: boolean; text: string } {
    if (work === "erase") {
      return drawing.marked
        ? { ready: true, text: "What is marked disappears." }
        : {
            ready: false,
            text: "Mark what should disappear, with its shadow.",
          };
    }
    const hasText = this.prompts.edit.trim() !== "";
    const isOptional = !this.#can("edit", "make_image");
    if (drawing.marked) {
      return hasText
        ? { ready: true, text: "Only what is marked changes." }
        : {
            ready: false,
            text: isOptional
              ? "Describe the change, or clear the mark to work on the whole picture."
              : "Describe what should be there.",
          };
    }
    return {
      ready: hasText || isOptional,
      text: "Nothing is marked, so the whole picture changes.",
    };
  }

  /** Changes what is marked, or the whole picture. */
  async run(drawing: Drawing, work: Work): Promise<void> {
    if (this.working || !this.hint(drawing, work).ready) {
      return;
    }
    drawing.cancel();
    const { board, marked, mark } = drawing;
    const size = board.size;
    const erases = work === "erase";
    const text = this.prompts[work].trim();
    const prompt = erases ? eraserPrompt(text) : text;
    const order = { model: this.model(work), prompt };
    // Such a model decides about the size.
    const isFree = !marked && !this.#can(work, "make_image");
    const takesMask = this.#can(work, "mask");
    this.result = null;
    await this.#work(async (signal) => {
      const rect = marked ? cutAround(marked, size) : board.all;
      const distances =
        marked && mark ? distancesTo(mark.covered, size, rect) : null;
      const cover = marked && distances ? soften(distances, marked) : null;
      const sent = isFree
        ? within(rect, MAX_UPSCALED_SIDE)
        : sizeForModel(rect);
      const original = (to: Size): HTMLCanvasElement =>
        canvas(to, (context) => {
          // Models do not know transparency.
          context.fillStyle = "#ffffff";
          context.fillRect(0, 0, to.width, to.height);
          const { x, y, width, height } = rect;
          const all = [0, 0, to.width, to.height] as const;
          context.drawImage(board.element, x, y, width, height, ...all);
        });
      const picture = original(sent);
      let free = cover;
      if (marked && distances && cover && erases) {
        // Many models get no mask, so they have to see what to fill.
        picture
          .getContext("2d")
          ?.drawImage(plate(cover, rect), 0, 0, sent.width, sent.height);
        if (takesMask) {
          const further = (BEYOND_HOLE * rect.width) / sent.width;
          free = soften(distances, marked, further);
        }
      }
      const mask = free && takesMask ? await maskOf(free, rect, sent) : null;
      const made = await api.generate(
        order,
        await encode(picture),
        mask,
        signal,
      );
      const bitmap = await createImageBitmap(made);
      signal.throwIfAborted();
      const shown = isFree ? within(bitmap, MAX_SIDE) : rect;
      const result = canvas(shown, (context) => {
        context.drawImage(bitmap, 0, 0, shown.width, shown.height);
        if (cover) {
          const all = [0, 0, rect.width, rect.height] as const;
          const pixels = context.getImageData(...all);
          if (erases) {
            const before = original(rect)
              .getContext("2d")
              ?.getImageData(...all);
            if (before) {
              matchTone(pixels.data, before.data, cover, rect);
            }
          }
          cover.forEach((value, at) => (pixels.data[at * 4 + 3] = value));
          context.putImageData(pixels, 0, 0);
        }
      });
      bitmap.close();
      this.split = 0;
      this.result = { canvas: result, rect, replaces: !cover };
    });
  }

  /** Makes a new picture. Null if there is none, and `problem` says why. */
  async make(prompt: string, size: Size): Promise<HTMLCanvasElement | null> {
    const asked = sizeForModel(size);
    let picture: HTMLCanvasElement | null = null;
    await this.#work(async (signal) => {
      const order = {
        model: this.model("make"),
        prompt,
        size: `${asked.width}x${asked.height}`,
      };
      const made = await api.generate(order, null, null, signal);
      const bitmap = await createImageBitmap(made);
      signal.throwIfAborted();
      // Some models do not care about the size, so the edges may be cut off.
      const scale = Math.max(
        size.width / bitmap.width,
        size.height / bitmap.height,
      );
      const [width, height] = [bitmap.width * scale, bitmap.height * scale];
      const [x, y] = [(size.width - width) / 2, (size.height - height) / 2];
      picture = canvas(size, (context) =>
        context.drawImage(bitmap, x, y, width, height),
      );
      bitmap.close();
    });
    return picture;
  }

  /** Puts the result into the picture. */
  apply(drawing: Drawing): void {
    const { result } = this;
    if (result) {
      this.result = null;
      drawing.place(result.canvas, result.replaces ? null : result.rect);
      drawing.clearMark();
    }
  }

  discard(): void {
    this.result = null;
  }

  /** Cancels the work, also in the engine. */
  stop(): void {
    this.#controller?.abort();
    this.#controller = null;
    this.working = false;
  }

  /** For another picture. */
  reset(): void {
    this.stop();
    this.discard();
    this.problem = "";
  }

  async #work(work: (signal: AbortSignal) => Promise<void>): Promise<void> {
    this.stop();
    const controller = new AbortController();
    this.#controller = controller;
    this.working = true;
    this.problem = "";
    try {
      await work(controller.signal);
    } catch (error) {
      if (!controller.signal.aborted) {
        this.problem = api.explain(error);
      }
    } finally {
      // Otherwise there is something new already.
      if (this.#controller === controller) {
        this.#controller = null;
        this.working = false;
      }
    }
  }
}

const isUpscaler = (can: Ability[]): boolean => !can.includes("make_image");

function canvas(
  { width, height }: Size,
  paint: (context: CanvasRenderingContext2D) => void,
): HTMLCanvasElement {
  const element = document.createElement("canvas");
  element.width = width;
  element.height = height;
  // The pixels are read, which is slow in the memory of a graphics card.
  const context = element.getContext("2d", { willReadFrequently: true });
  if (!context) {
    throw new Error("no canvas");
  }
  context.imageSmoothingQuality = "high";
  paint(context);
  return element;
}

/** Hides the thing, so that the model does not draw it again. */
function plate(cover: Uint8Array, rect: Rect): HTMLCanvasElement {
  return canvas(rect, (context) => {
    const pixels = toPlate(cover, HOLE);
    context.putImageData(new ImageData(pixels, rect.width, rect.height), 0, 0);
  });
}

async function maskOf(
  cover: Uint8Array,
  rect: Rect,
  sent: Size,
): Promise<Blob> {
  const mask = canvas(rect, (context) => {
    const pixels = new ImageData(toMask(cover), rect.width, rect.height);
    context.putImageData(pixels, 0, 0);
  });
  const scaled = canvas(sent, (context) =>
    context.drawImage(mask, 0, 0, sent.width, sent.height),
  );
  return encode(scaled);
}
