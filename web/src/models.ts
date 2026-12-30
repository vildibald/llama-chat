/** What a model can do, see `Ability` in media.rs. */
export type Ability =
  "chat" | "see" | "make_image" | "edit_image" | "mask" | "make_video";

export interface Model {
  id: string;
  can: Ability[];
}

/** Who gets the next message: the chat model, which has tools for pictures, or one for videos. */
export type Mode = "chat" | "video";

export const MODES: { mode: Mode; name: string }[] = [
  { mode: "chat", name: "Chat" },
  { mode: "video", name: "Video" },
];

const NEEDED: Record<Mode, Ability[]> = {
  chat: ["chat"],
  video: ["make_video"],
};

export function modelsFor(models: Model[], mode: Mode): string[] {
  const able = models.filter((model) =>
    NEEDED[mode].some((ability) => model.can.includes(ability)),
  );
  return able.map((model) => model.id);
}

/** What the user has chosen for videos. Empty means that the engine decides. */
export interface Choice {
  model: string;
  size: string;
  /** The seconds. */
  amount: string;
}

/** A message for a model that makes videos, see `Order` in media.rs. */
export interface Order {
  kind: "video";
  model: string;
  size?: string;
  seconds?: number;
}

export function toOrder(choice: Choice): Order {
  const order: Order = { kind: "video", model: choice.model };
  if (choice.size) {
    order.size = choice.size;
  }
  if (choice.amount) {
    order.seconds = Number(choice.amount);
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

export const LENGTHS: [string, string][] = [
  ["", "Any length"],
  ["3", "3 seconds"],
  ["5", "5 seconds"],
  ["8", "8 seconds"],
  ["10", "10 seconds"],
];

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
  if (mode === "video" && pictures > 1) {
    return "A video can begin with one picture only.";
  }
  if (mode === "chat" && pictures > 0 && !can("see")) {
    // The tools for pictures still can use them.
    return text ? "" : "This model cannot see pictures. Say what to do.";
  }
  return "";
}
