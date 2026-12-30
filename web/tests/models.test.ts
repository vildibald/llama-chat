import assert from "node:assert/strict";
import { test } from "node:test";

import { chatModels, namer, obstacle, type Model } from "../src/models.ts";

const models: Model[] = [
  { id: "eyes", can: ["chat", "see"] },
  { id: "blind", can: ["chat"] },
  { id: "painter", can: ["make_image", "edit_image"] },
  { id: "filmer", can: ["make_video"] },
];

test("only some models can answer", () => {
  assert.deepEqual(chatModels(models), ["eyes", "blind"]);
});

test("finds a model for names", () => {
  assert.equal(namer(models, "blind", false), "blind");
  assert.equal(namer(models, "blind", true), "eyes");
  assert.equal(namer(models, "gone", false), "eyes");
  assert.equal(namer(models.slice(1), "blind", true), undefined);
});

test("says what is in the way of a message", () => {
  const cases: [string, string, number, RegExp][] = [
    ["eyes", "", 1, /^$/],
    ["blind", "", 1, /cannot see/],
    ["blind", "Make it blue", 1, /^$/],
    ["blind", "Hello", 0, /^$/],
  ];
  for (const [model, text, pictures, expected] of cases) {
    assert.match(obstacle(models, model, text, pictures), expected);
  }
});
