/** 1 leaves the picture as it is. */
export interface Adjustment {
  brightness: number;
  contrast: number;
  saturation: number;
}

export const UNCHANGED: Adjustment = {
  brightness: 1,
  contrast: 1,
  saturation: 1,
};

/** The same for the preview, which the browser draws. */
export const toFilter = (by: Adjustment): string =>
  `brightness(${by.brightness}) contrast(${by.contrast}) saturate(${by.saturation})`;

const clamp = (value: number): number => Math.min(255, Math.max(0, value));

/** Changes the pixels as CSS filters do, because Safari has none for a canvas. */
export function adjust(pixels: Uint8ClampedArray, by: Adjustment): void {
  const { brightness, contrast, saturation: s } = by;
  const tone = Float32Array.from({ length: 256 }, (_, value) =>
    clamp((clamp(value * brightness) - 127.5) * contrast + 127.5),
  );
  for (let at = 0; at < pixels.length; at += 4) {
    const red = tone[pixels[at] ?? 0] ?? 0;
    const green = tone[pixels[at + 1] ?? 0] ?? 0;
    const blue = tone[pixels[at + 2] ?? 0] ?? 0;
    const grey = (0.213 * red + 0.715 * green + 0.072 * blue) * (1 - s);
    pixels[at] = grey + red * s;
    pixels[at + 1] = grey + green * s;
    pixels[at + 2] = grey + blue * s;
  }
}
