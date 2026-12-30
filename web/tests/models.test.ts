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
  { id: "filmer", can: ["make_video"] },
];

test("each mode has its models", () => {
  assert.deepEqual(modelsFor(models, "chat"), ["eyes", "blind"]);
  assert.deepEqual(modelsFor(models, "video"), ["filmer"]);
});

test("says what is in the way of a message", () => {
  const cases: [Mode, string, string, number, RegExp][] = [
    ["chat", "eyes", "", 1, /^$/],
    ["chat", "blind", "", 1, /cannot see/],
    ["chat", "blind", "Make it blue", 1, /^$/],
    ["video", "filmer", "Waves", 1, /^$/],
    ["video", "filmer", "Waves", 2, /one picture/],
  ];
  for (const [mode, model, text, pictures, expected] of cases) {
    assert.match(obstacle(models, mode, model, text, pictures), expected);
  }
});

test("only what the user has chosen is sent", () => {
  const none = { model: "m", size: "", amount: "" };
  assert.deepEqual(toOrder(none), { kind: "video", model: "m" });
  const chosen = { model: "m", size: "832x480", amount: "5" };
  assert.deepEqual(toOrder(chosen), {
    kind: "video",
    model: "m",
    size: "832x480",
    seconds: 5,
  });
});
