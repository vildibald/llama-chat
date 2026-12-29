/** Without opacity, which is kept apart. */
export interface Color {
  red: number;
  green: number;
  blue: number;
}

const two = (value: number): string =>
  Math.round(value).toString(16).padStart(2, "0");

/** As `<input type="color">` has it. */
export const toHex = ({ red, green, blue }: Color): string =>
  `#${two(red)}${two(green)}${two(blue)}`;

export function fromHex(hex: string): Color {
  const value = Number.parseInt(hex.slice(1, 7), 16);
  return { red: value >> 16, green: (value >> 8) & 255, blue: value & 255 };
}

/** With the opacity as the last two digits, if it is not full. */
export const toCode = (color: string, opacity: number): string =>
  opacity < 1 ? color + two(opacity * 255) : color;

/** Reads what a user types: `#rgb`, `#rrggbb` or `#rrggbbaa`, also without the `#`. */
export function readCode(
  text: string,
): { color: string; opacity: number } | null {
  let digits = text.trim().replace(/^#/, "").toLowerCase();
  if (!/^[0-9a-f]+$/.test(digits)) {
    return null;
  }
  if (digits.length === 3 || digits.length === 4) {
    digits = [...digits].map((digit) => digit + digit).join("");
  }
  if (digits.length !== 6 && digits.length !== 8) {
    return null;
  }
  const alpha = digits.slice(6) || "ff";
  return {
    color: `#${digits.slice(0, 6)}`,
    opacity: Math.round((Number.parseInt(alpha, 16) / 255) * 100) / 100,
  };
}
