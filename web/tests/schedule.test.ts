// Before the first date, because Node reads it only once.
process.env["TZ"] = "Europe/Bratislava";

import assert from "node:assert/strict";
import { test } from "node:test";

import { fromField, stateOf, toField } from "../src/schedule.ts";

test("an announcement is planned, visible and over", () => {
  const at = (starts_at: number | null, ends_at: number | null): string =>
    stateOf({ starts_at, ends_at }, 100);
  assert.equal(at(null, null), "visible");
  assert.equal(at(101, null), "planned");
  assert.equal(at(100, 101), "visible");
  assert.equal(at(null, 100), "over");
  assert.equal(at(50, 99), "over");
});

test("times are those of the browser", () => {
  const winter = Date.UTC(2027, 0, 5, 7, 3);
  assert.equal(toField(winter), "2027-01-05T08:03");
  const summer = Date.UTC(2027, 6, 5, 22, 30);
  assert.equal(toField(summer), "2027-07-06T00:30");
  for (const time of [winter, summer]) {
    assert.equal(fromField(toField(time)), time);
  }
});

test("a time can be left out", () => {
  assert.equal(toField(null), "");
  assert.equal(fromField(""), null);
});
