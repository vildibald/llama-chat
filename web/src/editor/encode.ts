export interface Job {
  bitmap: ImageBitmap;
  type: "image/png" | "image/jpeg";
  quality: number;
}

/**
 * The canvas as a file. A worker does it, because in the page, Chromium does it only when there is
 * nothing else to do, which can take seconds.
 */
export async function encode(
  canvas: HTMLCanvasElement,
  type: Job["type"] = "image/png",
): Promise<Blob> {
  const quality = 0.95;
  const blob =
    (await inWorker(canvas, type, quality)) ??
    // Older browsers.
    (await new Promise<Blob | null>((resolve) =>
      canvas.toBlob(resolve, type, quality),
    ));
  if (!blob) {
    throw new Error("the picture cannot be encoded");
  }
  return blob;
}

/** Null if the browser cannot do it. */
async function inWorker(
  canvas: HTMLCanvasElement,
  type: Job["type"],
  quality: number,
): Promise<Blob | null> {
  if (!("OffscreenCanvas" in window)) {
    return null;
  }
  const bitmap = await createImageBitmap(canvas);
  const worker = new Worker(new URL("./encode.worker.ts", import.meta.url), {
    type: "module",
  });
  try {
    return await new Promise<Blob | null>((resolve) => {
      worker.onmessage = ({ data }: MessageEvent<Blob | null>) => resolve(data);
      worker.onerror = () => resolve(null);
      const job: Job = { bitmap, type, quality };
      worker.postMessage(job, [bitmap]);
    });
  } finally {
    worker.terminate();
  }
}
