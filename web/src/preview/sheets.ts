import { readXlsx } from "hucre/xlsx";
import { mount } from "svelte";

import Sheets from "./Sheets.svelte";
import { toViews } from "./workbook";

export async function showSheets(
  bytes: ArrayBuffer,
  target: HTMLElement,
): Promise<void> {
  const workbook = await readXlsx(bytes, {
    readStyles: true,
    dates: "serial",
    maxTotalCells: 1_000_000,
    maxDecompressedBytes: 200_000_000,
  });
  const views = toViews(workbook, navigator.language);
  if (views.length === 0) {
    throw new Error("the workbook has no sheets");
  }
  mount(Sheets, { target, props: { views } });
}
