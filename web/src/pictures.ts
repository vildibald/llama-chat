import { ApiError } from "./api";
import type { FileInfo } from "./events";

/** Larger ones only make requests slow. Models scale them down anyway. */
const MAX_SIDE = 2048;
export const TYPES = ["image/png", "image/jpeg", "image/webp"];
export const ACCEPT = TYPES.join(",");

/** A picture or a document that goes with the next message. */
export interface Attachment {
  /** For the preview, and different for each. */
  url: string;
  name: string;
  /** The model gets its text. */
  isDocument?: boolean;
  /** A picture that the server has already. */
  stored?: FileInfo;
  file?: File;
}

/** Makes a file ready to be sent, which means: makes a picture smaller if it is large. Photos of phones are upright only after this, because
 *  the models do not read the note about their rotation. */
export async function prepare(file: File): Promise<Attachment> {
  // SVG is text.
  if (!file.type.startsWith("image/") || file.type === "image/svg+xml") {
    const url = URL.createObjectURL(file);
    return { url, name: file.name, file, isDocument: true };
  }
  if (!TYPES.includes(file.type)) {
    throw new ApiError("not-a-picture");
  }
  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(file, { imageOrientation: "from-image" });
  } catch {
    throw new ApiError("not-a-picture");
  }
  const scale = Math.min(1, MAX_SIDE / Math.max(bitmap.width, bitmap.height));
  let ready = file;
  if (scale < 1 || file.type === "image/jpeg") {
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(bitmap.width * scale));
    canvas.height = Math.max(1, Math.round(bitmap.height * scale));
    canvas
      .getContext("2d")
      ?.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    const blob = await new Promise<Blob | null>((resolve) =>
      canvas.toBlob(resolve, file.type, 0.92),
    );
    if (!blob) {
      throw new ApiError("not-a-picture");
    }
    ready = new File([blob], file.name, { type: blob.type });
  }
  bitmap.close();
  return { url: URL.createObjectURL(ready), name: file.name, file: ready };
}

/** Frees the memory of a preview. */
export function release(attachment: Attachment): void {
  if (attachment.file) {
    URL.revokeObjectURL(attachment.url);
  }
}
