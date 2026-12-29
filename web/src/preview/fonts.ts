/** Fonts of Office that phones and Linux do not have, and free ones of the same width. */
const TWINS: Record<string, string> = {
  calibri: "Carlito",
  cambria: "Caladea",
  arial: "Liberation Sans",
  "times new roman": "Liberation Serif",
  "courier new": "Liberation Mono",
};

const SERIF =
  /cambria|times|georgia|garamond|palatino|book|baskerville|caladea|(?<!sans[ -]?)serif/i;
const MONO = /courier|consolas|mono|menlo|lucida console/i;

/** Without this, browsers take their default font for a missing one, which is mostly Times. */
function withFallback(font: string): string {
  const name = font.trim().replace(/^["']|["']$/g, "");
  const twin = TWINS[name.toLowerCase()];
  const kind = MONO.test(name)
    ? "monospace"
    : SERIF.test(name)
      ? "serif"
      : "sans-serif";
  return [font.trim(), ...(twin ? [`"${twin}"`] : []), kind].join(", ");
}

/** For the styles that docx-preview writes. The fonts of the theme are variables there. */
export function addFallbacks(css: string): string {
  return css.replace(
    /(--docx-\w+-font|font-family)(:\s*)([^;}]+)/g,
    (all, name: string, colon: string, font: string) =>
      font.includes("var(") ? all : name + colon + withFallback(font),
  );
}

/** Bullets are characters of the fonts Symbol and Wingdings, which only Windows and Macs have. */
const BULLETS: Record<string, string> = {
  "\uf0a7": "▪",
  "\uf0a8": "◻",
  "\uf0d8": "➢",
  "\uf0e0": "→",
  "\uf0fc": "✓",
  "\uf076": "❖",
  "\uf02d": "–",
};

export const replaceBullets = (css: string): string =>
  css.replace(/[\uf000-\uf0ff]/g, (bullet) => BULLETS[bullet] ?? "•");
