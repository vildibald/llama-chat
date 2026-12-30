/** What a model can do, see `Ability` in media.rs. */
export type Ability =
  "chat" | "see" | "make_image" | "edit_image" | "mask" | "make_video";

export interface Model {
  id: string;
  can: Ability[];
}

/** Those that can answer in a conversation. */
export const chatModels = (models: Model[]): string[] =>
  models.filter(({ can }) => can.includes("chat")).map(({ id }) => id);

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
