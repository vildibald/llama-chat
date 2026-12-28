/** What a model can do, see `Ability` in media.rs. */
export type Ability =
  "chat" | "see" | "make_image" | "edit_image" | "mask" | "make_video";

export interface Model {
  id: string;
  can: Ability[];
}

/** Who gets the next message: the chat model, or one for pictures or videos. */
export type Mode = "chat" | "image" | "video";

export const MODES: { mode: Mode; name: string }[] = [
  { mode: "chat", name: "Chat" },
  { mode: "image", name: "Image" },
  { mode: "video", name: "Video" },
];

const NEEDED: Record<Mode, Ability[]> = {
  chat: ["chat"],
  image: ["make_image", "edit_image"],
  video: ["make_video"],
};

export function modelsFor(models: Model[], mode: Mode): string[] {
  const able = models.filter((model) =>
    NEEDED[mode].some((ability) => model.can.includes(ability)),
  );
  return able.map((model) => model.id);
}

/** What the user has chosen for pictures or videos. Empty means that the engine decides. */
export interface Choice {
  model: string;
  size: string;
  /** The number of pictures, or the seconds of a video. */
  amount: string;
}

/** A message for a model that makes pictures or videos, see `Order` in media.rs. */
export interface Order {
  kind: "image" | "video";
  model: string;
  size?: string;
  n?: number;
  seconds?: number;
}

export function toOrder(kind: "image" | "video", choice: Choice): Order {
  const order: Order = { kind, model: choice.model };
  if (choice.size) {
    order.size = choice.size;
  }
  if (choice.amount) {
    order[kind === "image" ? "n" : "seconds"] = Number(choice.amount);
  }
  return order;
}

export const SIZES: Record<"image" | "video", [string, string][]> = {
  image: [
    ["", "Any size"],
    ["1024x1024", "Square"],
    ["1216x832", "Landscape"],
    ["832x1216", "Portrait"],
    ["1536x1536", "Large square"],
  ],
  video: [
    ["", "Any size"],
    ["832x480", "Landscape"],
    ["480x832", "Portrait"],
    ["1280x720", "Large landscape"],
    ["720x1280", "Large portrait"],
  ],
};

export const AMOUNTS: Record<"image" | "video", [string, string][]> = {
  image: [
    ["", "1 picture"],
    ["2", "2 pictures"],
    ["3", "3 pictures"],
    ["4", "4 pictures"],
  ],
  video: [
    ["", "Any length"],
    ["3", "3 seconds"],
    ["5", "5 seconds"],
    ["8", "8 seconds"],
    ["10", "10 seconds"],
  ],
};

/** How many pictures a message can have. */
export const MAX_PICTURES = 4;

/** Why a message cannot be sent as it is. Empty when it can. */
export function obstacle(
  models: Model[],
  mode: Mode,
  model: string,
  text: string,
  pictures: number,
): string {
  const can = (ability: Ability): boolean =>
    models.find((entry) => entry.id === model)?.can.includes(ability) ?? false;
  if (mode === "image" && pictures > 0 && !can("edit_image")) {
    return "This model cannot change pictures.";
  }
  if (mode === "image" && pictures === 0 && !can("make_image")) {
    return "This model needs a picture to work on.";
  }
  if (mode === "video" && pictures > 1) {
    return "A video can begin with one picture only.";
  }
  if (mode === "chat" && pictures > 0 && !can("see")) {
    // The tools for pictures still can use them.
    return text ? "" : "This model cannot see pictures. Say what to do.";
  }
  return "";
}
