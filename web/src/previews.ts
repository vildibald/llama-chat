import type { FileInfo } from "./events.ts";

/** What preview.html can show. */
export type Format = "docx" | "pptx" | "xlsx";

/** From the page to the frame. */
export interface Task {
  format: Format;
  bytes: ArrayBuffer;
}

/** From the frame to the page. */
export type Report =
  | { state: "ready" }
  | { state: "shown" }
  | { state: "failed" }
  | { state: "close" };

/** In bytes. */
export const MAX_SIZE = 20 * 1000 * 1000;

const OFFICE = "application/vnd.openxmlformats-officedocument.";
const TYPES: Record<string, Format> = {
  [`${OFFICE}wordprocessingml.document`]: "docx",
  [`${OFFICE}presentationml.presentation`]: "pptx",
  [`${OFFICE}spreadsheetml.sheet`]: "xlsx",
};

/** Null if there is no preview for the file. */
export function formatOf({ mime, name }: FileInfo): Format | null {
  const [, ending] = /\.(docx|pptx|xlsx)$/i.exec(name) ?? [];
  // Some tools do not know the type of their files.
  return TYPES[mime] ?? (ending?.toLowerCase() as Format | undefined) ?? null;
}
