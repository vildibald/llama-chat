/** What a model can do, see `Ability` in media.rs. */
export type Ability =
  "chat" | "see" | "make_image" | "edit_image" | "mask" | "make_video";

export interface Model {
  id: string;
  can: Ability[];
  /** For which of that an admin prefers it. */
  preferred: Ability[];
  /** How much it can think, if an admin of llama-lb has set that. */
  reasoning_efforts?: string[];
  default_reasoning_effort?: string;
}

/** The model for each work that an admin prefers. Empty: none. */
export type Preferred = Record<
  "make_image" | "edit_image" | "make_video",
  string
>;

/** Those that can answer in a conversation. */
export const chatModels = (models: Model[]): string[] =>
  models.filter(({ can }) => can.includes("chat")).map(({ id }) => id);

export interface Choice {
  id: string;
  /** What it cannot do, if others can do more, and whether an admin prefers it. */
  note: string;
}

/** How much a model can think. Empty if there is nothing to choose. */
export function efforts(models: Model[], model: string): Choice[] {
  const found = models.find(({ id }) => id === model);
  const levels = found?.reasoning_efforts ?? [];
  return levels.length === 0
    ? []
    : [
        { id: "", note: found?.default_reasoning_effort ?? "" },
        ...levels.map((id) => ({ id, note: "" })),
      ];
}

/** Those for the tools for pictures. */
export const imageModels = (models: Model[]): Choice[] =>
  models.flatMap(({ id, can, preferred }) => {
    const makes = can.includes("make_image");
    const edits = can.includes("edit_image");
    if (!makes && !edits) {
      return [];
    }
    const only = !edits
      ? "only new pictures"
      : !makes
        ? "only changes pictures"
        : "";
    const forNew = preferred.includes("make_image");
    const forChanges = preferred.includes("edit_image");
    // Without a word about the only thing that it can do.
    const usual =
      forNew === forChanges || only
        ? "preferred"
        : `preferred for ${forNew ? "new pictures" : "changes"}`;
    const notes = [only, forNew || forChanges ? usual : ""];
    return [{ id, note: notes.filter(Boolean).join(", ") }];
  });

/** Those for the tool for videos. */
export const videoModels = (models: Model[]): Choice[] =>
  models
    .filter(({ can }) => can.includes("make_video"))
    .map(({ id, preferred }) => ({
      id,
      note: preferred.includes("make_video") ? "preferred" : "",
    }));

/** Those for a work of the editor. It begins with the first one. */
export function editorModels(
  models: Model[],
  work: "make_image" | "edit_image",
  erases = false,
): string[] {
  const rank = ({ can, preferred }: Model): number => {
    if (preferred.includes(work)) {
      return 0;
    }
    // Upscalers are seldom what is meant.
    return can.includes("make_image") ? 1 : 2;
  };
  return (
    models
      .filter(({ can }) => can.includes(work))
      // An upscaler would bring back what should go.
      .filter(
        ({ can }) =>
          !erases || can.includes("make_image") || can.includes("mask"),
      )
      .sort((a, b) => rank(a) - rank(b))
      .map(({ id }) => id)
  );
}

/** The one that finds names: the usual one, or another one if it cannot see but has to. */
export function namer(
  models: Model[],
  usual: string,
  hasToSee: boolean,
): string | undefined {
  const able = models.filter(
    ({ can }) => can.includes("chat") && (!hasToSee || can.includes("see")),
  );
  return (able.find(({ id }) => id === usual) ?? able[0])?.id;
}

/** For new pictures, which can also have any other size. */
export const SIZES: [string, string][] = [
  ["1024x1024", "Square"],
  ["1216x832", "Landscape"],
  ["832x1216", "Portrait"],
  ["1536x1536", "Large square"],
];

/** How many pictures a message can have. */
export const MAX_PICTURES = 4;
/** How many other files. */
export const MAX_DOCUMENTS = 4;
/** Of all files of a message, in bytes. */
export const MAX_UPLOAD = 20 * 1024 * 1024;

/** Why a message cannot be sent as it is. Empty when it can. */
export function obstacle(
  models: Model[],
  model: string,
  text: string,
  pictures: number,
): string {
  const canSee = models.find(({ id }) => id === model)?.can.includes("see");
  // The tools for pictures still can use them.
  return pictures > 0 && !canSee && !text
    ? "This model cannot see pictures. Say what to do."
    : "";
}
