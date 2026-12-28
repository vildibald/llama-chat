import assert from "node:assert/strict";
import { test } from "node:test";

import { render } from "../src/markdown.ts";

test("highlights code and escapes the rest", () => {
  const html = render('```js\nconst a = "<b>";\n```');
  assert.match(html, /<span>js<\/span>/);
  assert.match(html, /<span class="hljs-keyword">const<\/span>/);
  assert.match(html, /&lt;b&gt;/);
  assert.match(render("```<i>\n<b>\n```"), /<span>&lt;i&gt;<\/span>/);
  // While it streams, the end is missing.
  assert.match(render("```unknown\n<b>"), /<code>&lt;b&gt;/);
});

test("lets nothing through that runs, loads or styles", () => {
  const html = render(
    [
      "<script>alert(1)</script> <img src=x onerror=alert(1)>",
      "[a](javascript:alert(1)) [b](data:text/html,x) [c](vbscript:x)",
      '![pixel" onerror="x](https://evil.example/p.png)',
      "| a | b |\n|--:|:-:|\n| 1 | 2 |",
    ].join("\n\n"),
  );
  assert.doesNotMatch(
    html,
    /<(script|img)|style=|href="(javascript|data|vbscript)/,
  );
  assert.doesNotMatch(html, /<[^>]* onerror/);
  assert.match(html, /<a href="https:\/\/evil.example\/p.png" target="_blank"/);
  assert.match(html, /<td class="right">1/);
});

test("links open in a new tab", () => {
  for (const text of ["https://a.example", "[x](https://a.example)"]) {
    assert.match(
      render(text),
      /<a href="https:\/\/a.example" target="_blank" rel="noopener noreferrer">/,
    );
  }
});
