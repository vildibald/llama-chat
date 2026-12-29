import { parseAsync, renderDocument } from "docx-preview";

import { addFallbacks, replaceBullets } from "./fonts";

/** What is used here of the parts of a document, which docx-preview does not describe. */
interface Style {
  id: string | null;
  target: string | null;
  isDefault: boolean;
  linked: string | null;
}

interface Node {
  type?: string;
  styleName?: string | null;
  children?: Node[];
}

interface Parts {
  stylesPart?: { styles: Style[] };
  /** The text, and headers and footers. */
  parts: { body?: Node; rootElement?: Node }[];
}

const OPTIONS = {
  // HTML inside the document, in frames of its own.
  renderAltChunks: false,
};

export async function showDocument(
  bytes: ArrayBuffer,
  target: HTMLElement,
): Promise<void> {
  const parsed = (await parseAsync(bytes, OPTIONS)) as Parts;
  correctStyles(parsed);
  target.append(...(await renderDocument(parsed, OPTIONS)));
  for (const style of target.querySelectorAll("style")) {
    style.textContent = replaceBullets(addFallbacks(style.textContent ?? ""));
  }
  for (const part of target.querySelectorAll('[style*="font-family"]')) {
    const css = addFallbacks(part.getAttribute("style") ?? "");
    part.setAttribute("style", css);
  }
  fit(target);
  addEventListener("resize", () => fit(target));
}

/** docx-preview takes some styles otherwise than Word does. */
function correctStyles({ stylesPart, parts }: Parts): void {
  const styles = stylesPart?.styles ?? [];
  for (const style of styles) {
    // It would overwrite a style for paragraphs with the one for letters that belongs to it.
    style.linked = null;
  }
  const usual = styles.find(
    ({ isDefault, target }) => isDefault && target === "p",
  );
  if (!usual) {
    return;
  }
  // Otherwise paragraphs without a style would not get all of it, such as the font.
  const visit = (node: Node): void => {
    if (node.type === "paragraph") {
      node.styleName ||= usual.id;
    }
    node.children?.forEach(visit);
  };
  for (const { body, rootElement } of parts) {
    for (const node of [body, rootElement]) {
      if (node) {
        visit(node);
      }
    }
  }
}

/** Pages have a fixed size, which is too wide for phones. */
function fit(target: HTMLElement): void {
  target.style.zoom = "1";
  const pages = [
    ...target.querySelectorAll<HTMLElement>(".docx-wrapper > section"),
  ];
  const margin = 16;
  const width =
    Math.max(0, ...pages.map((page) => page.offsetWidth)) + 2 * margin;
  const room = document.documentElement.clientWidth;
  target.style.zoom = String(Math.min(1, room / width));
}
