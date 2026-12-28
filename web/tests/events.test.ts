import assert from "node:assert/strict";
import { test } from "node:test";

import { readEvents, type AnswerEvent } from "../src/events.ts";

const stream =
  ': keep-alive\n\nevent: text\ndata: {"delta":"Grüß 🦙\\n\\n"}\n\n' +
  'event: error\ndata: {"error":"model-busy"}\n\nevent: text\ndata: {"del';

function inPieces(size: number): ReadableStream<Uint8Array<ArrayBuffer>> {
  const bytes = new TextEncoder().encode(stream);
  let at = 0;
  return new ReadableStream({
    pull(controller) {
      if (at >= bytes.length) {
        controller.close();
      } else {
        controller.enqueue(bytes.slice(at, (at += size)));
      }
    },
  });
}

test("finds the same events for every size of pieces", async () => {
  for (const size of [1, 2, 3, 7, 50, 1000]) {
    const events: AnswerEvent[] = [];
    for await (const event of readEvents(inPieces(size))) {
      events.push(event);
    }
    assert.deepEqual(events, [
      { name: "text", data: { delta: "Grüß 🦙\n\n" } },
      { name: "error", data: { error: "model-busy" } },
    ]);
  }
});

test("closes the connection when nobody reads on", async () => {
  let isCancelled = false;
  const body = new ReadableStream({
    pull: (controller) => {
      controller.enqueue(new TextEncoder().encode(stream));
    },
    cancel: () => {
      isCancelled = true;
    },
  });
  for await (const _ of readEvents(body)) {
    break;
  }
  assert.ok(isCancelled);
});
