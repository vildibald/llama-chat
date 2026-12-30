<!--
  Explains what is under the mouse or has the focus, if it has a `data-hint`. With `data-keys`, it
  names the shortcut too. The hints of browsers come late and look foreign.
-->
<script lang="ts">
  /** Nothing flickers while the mouse only passes. */
  const DELAY = 400;
  const GAP = 8;

  let box = $state<HTMLElement>();
  let shown = $state.raw({ name: "", text: "", keys: "" });
  let target: HTMLElement | null = null;
  let timer = 0;
  /** The next one comes at once if there was one just now. */
  let hiddenAt = -Infinity;

  const hinted = (node: EventTarget | null): HTMLElement | null =>
    node instanceof Element ? node.closest<HTMLElement>("[data-hint]") : null;

  function hide(): void {
    clearTimeout(timer);
    if (box?.matches(":popover-open")) {
      box.hidePopover();
      hiddenAt = performance.now();
    }
    target?.removeAttribute("aria-describedby");
    target = null;
  }

  function expect(node: HTMLElement | null, delay: number): void {
    if (node === target) {
      return;
    }
    hide();
    target = node;
    if (node) {
      const isNext = performance.now() - hiddenAt < 300;
      timer = window.setTimeout(() => show(node), isNext ? 0 : delay);
    }
  }

  function show(node: HTMLElement): void {
    if (!box || !node.isConnected) {
      return;
    }
    const { hint = "", keys = "" } = node.dataset;
    const name = node.getAttribute("aria-label") ?? node.textContent.trim();
    shown = { name, text: hint, keys };
    node.setAttribute("aria-describedby", box.id);
    box.showPopover();
    // The text has to be there before its size is known.
    requestAnimationFrame(() => place(node));
  }

  /** Beside the panels at the sides, and otherwise below or above. */
  function place(node: HTMLElement): void {
    if (!box) {
      return;
    }
    const at = node.getBoundingClientRect();
    const { offsetWidth: width, offsetHeight: height } = box;
    const panel = node.closest("[role=toolbar], aside");
    const isBeside = panel !== null && panel.clientHeight > panel.clientWidth;
    let left = at.left + at.width / 2 - width / 2;
    let top = at.bottom + GAP;
    if (isBeside) {
      const edge = panel.getBoundingClientRect();
      const isLeft = edge.left < innerWidth / 2;
      left = isLeft ? edge.right + GAP : edge.left - GAP - width;
      top = at.top + at.height / 2 - height / 2;
    } else if (top + height > innerHeight - GAP) {
      top = at.top - GAP - height;
    }
    const within = (value: number, most: number): number =>
      Math.max(GAP, Math.min(value, most - GAP));
    box.style.left = `${within(left, innerWidth - width)}px`;
    box.style.top = `${within(top, innerHeight - height)}px`;
  }
</script>

<svelte:window
  onpointerover={(event) => {
    // A finger does not hover.
    if (event.pointerType !== "touch") {
      expect(hinted(event.target), DELAY);
    }
  }}
  onpointerdown={hide}
  onkeydown={hide}
  onwheel={hide}
  onblur={hide}
  onfocusin={(event) => {
    const node = hinted(event.target);
    expect(node?.matches(":focus-visible") ? node : null, 0);
  }}
/>

<div bind:this={box} id="editor-hint" role="tooltip" popover="manual">
  <strong>{shown.name}</strong>
  {#if shown.keys}<kbd>{shown.keys}</kbd>{/if}
  <p>{shown.text}</p>
</div>

<style>
  div {
    position: fixed;
    inset: auto;
    width: max-content;
    max-width: min(17rem, calc(100vw - 1rem));
    margin: 0;
    padding: 0.5rem 0.7rem;
    border: 1px solid var(--axis);
    border-radius: 8px;
    background: var(--surface);
    color: var(--ink);
    box-shadow: 0 2px 10px rgb(0 0 0 / 25%);
    font-size: 13px;
    pointer-events: none;
  }

  kbd {
    margin-left: 0.35rem;
    padding: 0.05rem 0.35rem;
    border: 1px solid var(--axis);
    border-radius: 4px;
    color: var(--ink-2);
    font: inherit;
    font-size: 12px;
  }

  p {
    margin: 0.15rem 0 0;
    color: var(--ink-2);
  }
</style>
