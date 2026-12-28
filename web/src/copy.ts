/**
 * The buttons above code are part of the text that markdown.ts renders, so they cannot have
 * listeners. This is an attachment for the element around the text.
 */
export function copyCode(node: HTMLElement): () => void {
  const listener = (event: MouseEvent): void => {
    const button = event.target;
    if (button instanceof HTMLElement && "copy" in button.dataset) {
      const code = button.closest(".code")?.querySelector("code");
      void navigator.clipboard
        .writeText(code?.textContent ?? "")
        .then(() => (button.textContent = "Copied"));
      setTimeout(() => (button.textContent = "Copy"), 1500);
    }
  };
  node.addEventListener("click", listener);
  return () => node.removeEventListener("click", listener);
}
