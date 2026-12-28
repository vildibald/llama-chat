import assert from "node:assert/strict";
import { test } from "node:test";

import {
  modelsFor,
  obstacle,
  toOrder,
  type Mode,
  type Model,
} from "../src/models.ts";

const models: Model[] = [
  { id: "eyes", can: ["chat", "see"] },
  { id: "blind", can: ["chat"] },
  { id: "painter", can: ["make_image", "edit_image"] },
  { id: "upscaler", can: ["edit_image"] },
  { id: "drawer", can: ["make_image"] },
  { id: "filmer", can: ["make_video"] },
];

test("each mode has its models", () => {
  assert.deepEqual(modelsFor(models, "chat"), ["eyes", "blind"]);
  const image = ["painter", "upscaler", "drawer"];
  assert.deepEqual(modelsFor(models, "image"), image);
  assert.deepEqual(modelsFor(models, "video"), ["filmer"]);
});

test("says what is in the way of a message", () => {
  const cases: [Mode, string, string, number, RegExp][] = [
    ["chat", "eyes", "", 1, /^$/],
    ["chat", "blind", "", 1, /cannot see/],
    ["chat", "blind", "Make it blue", 1, /^$/],
    ["image", "painter", "A cat", 0, /^$/],
    ["image", "upscaler", "", 0, /needs a picture/],
    ["image", "upscaler", "", 1, /^$/],
    ["image", "drawer", "Blue", 1, /cannot change/],
    ["video", "filmer", "Waves", 1, /^$/],
    ["video", "filmer", "Waves", 2, /one picture/],
  ];
  for (const [mode, model, text, pictures, expected] of cases) {
    assert.match(obstacle(models, mode, model, text, pictures), expected);
  }
});

test("only what the user has chosen is sent", () => {
  const none = { model: "m", size: "", amount: "" };
  assert.deepEqual(toOrder("image", none), { kind: "image", model: "m" });
  const chosen = { model: "m", size: "832x480", amount: "5" };
  assert.deepEqual(toOrder("video", chosen), {
    kind: "video",
    model: "m",
    size: "832x480",
    seconds: 5,
  });
});
