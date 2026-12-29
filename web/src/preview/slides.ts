import { PptxViewer, RECOMMENDED_ZIP_LIMITS } from "@aiden0z/pptx-renderer";

export async function showSlides(
  bytes: ArrayBuffer,
  target: HTMLElement,
): Promise<void> {
  const scroller = document.createElement("div");
  scroller.className = "slides";
  scroller.tabIndex = 0;
  const list = document.createElement("div");
  scroller.append(list);
  target.append(scroller);
  await PptxViewer.open(bytes, list, {
    zipLimits: RECOMMENDED_ZIP_LIMITS,
    externalMedia: "block",
    // It would load a program for PDF from elsewhere.
    pdfjs: false,
    lazySlides: true,
    lazyMedia: true,
    scrollContainer: scroller,
    listOptions: { windowed: true },
  });
}
