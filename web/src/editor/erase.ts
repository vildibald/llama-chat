import type { Color } from "./colors.ts";

/**
 * The mark on the screen, and what hides the thing from the model. Of a grey area, some make a stone,
 * but nothing looks like this.
 */
export const HOLE: Color = { red: 255, green: 0, blue: 255 };

const PROMPT =
  "The flat magenta area is a hole in the photo. Fill it completely with the background that " +
  "continues around it, as if nothing had ever been there. Match the texture, light, perspective " +
  "and grain. Remove shadows and reflections of what was there. Add no new objects, people or " +
  "text. Leave everything else as it is.";

/** What a model is told when the user erases something. */
export const eraserPrompt = (wish: string): string =>
  wish.trim() ? `${PROMPT} ${wish.trim()}` : PROMPT;
