/** The page in the frame of a preview. It gets a file that nobody has checked, so it has no access to
 * anything else, see web.rs. */
import type { Report, Task } from "../previews";
import "../colors.css";
import "./preview.css";

const target = document.querySelector<HTMLElement>("#preview");

function report(message: Report): void {
  // This page has no origin that could be named, and there are no secrets in the message.
  parent.postMessage(message, "*");
}

async function show(
  { format, bytes }: Task,
  target: HTMLElement,
): Promise<void> {
  if (format === "docx") {
    await (await import("./document")).showDocument(bytes, target);
  } else if (format === "pptx") {
    await (await import("./slides")).showSlides(bytes, target);
  } else {
    await (await import("./sheets")).showSheets(bytes, target);
  }
}

let isUsed = false;

addEventListener("message", ({ source, data }: MessageEvent<Task>) => {
  // JSZip sends messages to its own window.
  if (source !== parent || isUsed || !target) {
    return;
  }
  isUsed = true;
  show(data, target).then(
    () => report({ state: "shown" }),
    (error: unknown) => {
      console.warn("no preview:", error);
      report({ state: "failed" });
    },
  );
});

// Links would replace the preview.
for (const event of ["click", "auxclick"]) {
  addEventListener(
    event,
    (event) => {
      const link = event.target instanceof Element && event.target.closest("a");
      if (link && !link.getAttribute("href")?.startsWith("#")) {
        event.preventDefault();
      }
    },
    true,
  );
}

// The page does not get the keys that are pressed in here.
addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    report({ state: "close" });
  }
});

report({ state: "ready" });
