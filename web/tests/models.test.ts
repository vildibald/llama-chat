import assert from "node:assert/strict";
import { test } from "node:test";

import {
  chatModels,
  editorModels,
  efforts,
  imageModels,
  namer,
  obstacle,
  videoModels,
  type Model,
} from "../src/models.ts";

const models: Model[] = [
  { id: "eyes", can: ["chat", "see"], preferred: [] },
  { id: "blind", can: ["chat"], preferred: [] },
  { id: "painter", can: ["make_image", "edit_image"], preferred: [] },
  { id: "filmer", can: ["make_video"], preferred: [] },
];

test("only some models can answer", () => {
  assert.deepEqual(chatModels(models), ["eyes", "blind"]);
});

test("only some models have efforts", () => {
  const all: Model[] = [
    ...models,
    { id: "a", can: ["chat"], preferred: [], reasoning_efforts: ["low"] },
    {
      id: "b",
      can: ["chat"],
      preferred: [],
      reasoning_efforts: ["none", "high"],
      default_reasoning_effort: "high",
    },
  ];
  const found = (id: string) =>
    efforts(all, id).map(({ id, note }) => [id, note]);
  assert.deepEqual(found("eyes"), []);
  assert.deepEqual(found("gone"), []);
  assert.deepEqual(found("a"), [
    ["", ""],
    ["low", ""],
  ]);
  assert.deepEqual(found("b"), [
    ["", "high"],
    ["none", ""],
    ["high", ""],
  ]);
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

test("finds the models for pictures and videos", () => {
  const all: Model[] = [
    ...models,
    { id: "upscaler", can: ["edit_image"], preferred: [] },
    { id: "dreamer", can: ["make_image", "make_video"], preferred: [] },
  ];
  assert.deepEqual(imageModels(all), [
    { id: "painter", note: "" },
    { id: "upscaler", note: "only changes pictures" },
    { id: "dreamer", note: "only new pictures" },
  ]);
  assert.deepEqual(
    videoModels(all).map(({ id }) => id),
    ["filmer", "dreamer"],
  );
  assert.deepEqual(imageModels(models.slice(0, 2)), []);
});

test("says which models are preferred", () => {
  const both: Model["can"] = ["make_image", "edit_image"];
  const all: Model[] = [
    { id: "all", can: both, preferred: both },
    { id: "new", can: both, preferred: ["make_image"] },
    { id: "changes", can: both, preferred: ["edit_image"] },
    { id: "sketcher", can: ["make_image"], preferred: ["make_image"] },
    { id: "filmer", can: ["make_video"], preferred: ["make_video"] },
  ];
  assert.deepEqual(
    imageModels(all).map(({ note }) => note),
    [
      "preferred",
      "preferred for new pictures",
      "preferred for changes",
      "only new pictures, preferred",
    ],
  );
  assert.deepEqual(videoModels(all), [{ id: "filmer", note: "preferred" }]);
});

test("the editor begins with the preferred model, and not with an upscaler", () => {
  const upscaler: Model = { id: "up", can: ["edit_image"], preferred: [] };
  const other: Model = {
    id: "other",
    can: ["make_image", "edit_image"],
    preferred: ["edit_image"],
  };
  assert.deepEqual(editorModels([upscaler, ...models], "edit_image"), [
    "painter",
    "up",
  ]);
  const all = [upscaler, ...models, other];
  assert.deepEqual(editorModels(all, "edit_image"), ["other", "painter", "up"]);
  assert.deepEqual(editorModels(all, "make_image"), ["painter", "other"]);
  // An upscaler cannot erase, but a model with a mask can.
  const masker: Model = {
    id: "masker",
    can: ["edit_image", "mask"],
    preferred: [],
  };
  assert.deepEqual(editorModels([...all, masker], "edit_image", true), [
    "other",
    "painter",
    "masker",
  ]);
});
