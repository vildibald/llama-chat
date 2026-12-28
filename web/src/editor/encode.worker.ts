import type { Job } from "./encode.ts";

/** Answers with the file, or null if there is none. */
self.onmessage = async ({ data }: MessageEvent<Job>): Promise<void> => {
  const { bitmap, type, quality } = data;
  let blob: Blob | null = null;
  try {
    const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
    // Without a graphics card, because the pixels only go through.
    const context = canvas.getContext("2d", { willReadFrequently: true });
    context?.drawImage(bitmap, 0, 0);
    blob = context && (await canvas.convertToBlob({ type, quality }));
  } catch {
    // The page tries it itself.
  }
  bitmap.close();
  self.postMessage(blob);
};
