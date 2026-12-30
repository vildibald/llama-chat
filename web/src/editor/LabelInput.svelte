<script lang="ts">
  import { untrack } from "svelte";

  import { toCode } from "./colors";
  import type { Drawing } from "./drawing.svelte";
  import {
    baseOf,
    boxOf,
    FONT,
    FONT_WEIGHT,
    LINE_HEIGHT,
    MARGIN,
    type Label,
  } from "./labels";

  let {
    drawing,
    label,
    scale,
    caret = $bindable(),
  }: {
    drawing: Drawing;
    label: Label;
    scale: number;
    /** How many characters are before the cursor. */
    caret: number;
  } = $props();

  const box = $derived(boxOf(label));
  const letters = $derived(label.size * scale);
  /** Otherwise the field cuts off letters that are larger than their line. */
  const margin = $derived(letters * MARGIN);

  const font = $derived(
    `${FONT_WEIGHT} ${letters}px/${letters * LINE_HEIGHT}px ${FONT}`,
  );

  let probe = $state<HTMLElement>();
  /** Browsers put letters on whole pixels of the page, so the field has to make up for that. */
  let shift = $state(0);

  $effect(() => {
    void font;
    const foot = probe?.firstElementChild;
    if (probe && foot) {
      const base =
        foot.getBoundingClientRect().bottom - probe.getBoundingClientRect().top;
      shift = baseOf(label.size) * scale - base;
    }
  });

  function begin(node: HTMLTextAreaElement): () => void {
    const id = untrack(() => label.id);
    node.focus({ preventScroll: true });
    node.setSelectionRange(node.value.length, node.value.length);
    caret = node.value.length;
    // Typing also ends when the user goes to the chats. During the teardown itself, Svelte still
    // gives the values from before it.
    return () =>
      queueMicrotask(() => {
        if (drawing.typing?.id === id) {
          drawing.settle();
        }
      });
  }

  function press(event: KeyboardEvent): void {
    // This one belongs to the keyboard for languages with many characters.
    if (event.key === "Escape" && !event.isComposing) {
      event.preventDefault();
      drawing.settle();
    }
  }

  const note = (event: { currentTarget: HTMLTextAreaElement }): void => {
    caret = event.currentTarget.selectionEnd;
  };
</script>

<!-- A pointer in here moves the cursor, and does not draw. -->
<textarea
  aria-label="Text on the picture"
  spellcheck="false"
  autocapitalize="sentences"
  value={label.text}
  style:left="{label.x * scale - margin}px"
  style:top="{label.y * scale - margin + shift}px"
  style:width="{box.width * scale + 2 * margin + 2}px"
  style:height="{box.height * scale + 2 * margin}px"
  style:padding="{margin}px"
  style:font
  style:color={toCode(label.color, label.opacity)}
  style:caret-color={label.color}
  {@attach begin}
  oninput={(event) => {
    drawing.setText(event.currentTarget.value);
    note(event);
  }}
  onselect={note}
  onkeyup={note}
  onkeydown={press}
  onpointerdown={(event) => event.stopPropagation()}
  onpointerup={note}
  onblur={(event) => {
    // Another window has the focus now, and gives it back.
    if (document.activeElement !== event.currentTarget) {
      drawing.settle();
    }
  }}></textarea>
<!-- Shows where the letters of the first line stand. -->
<div class="probe" aria-hidden="true" style:font bind:this={probe}>
  <i></i>
</div>

<style>
  .probe {
    position: absolute;
    top: 0;
    left: 0;
    visibility: hidden;
  }

  .probe i {
    display: inline-block;
  }

  textarea {
    position: absolute;
    box-sizing: border-box;
    margin: 0;
    overflow: hidden;
    border: 0;
    border-radius: 0;
    outline: 1px dashed #000;
    background: none;
    box-shadow: 0 0 0 1px rgb(255 255 255 / 70%);
    white-space: pre;
    resize: none;
    user-select: text;
    -webkit-user-select: text;
    cursor: text;
    /* Letters are as wide as in the picture, also if they are small. */
    text-rendering: geometricPrecision;
  }
</style>
